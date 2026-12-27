//! The certificates the system trusts for TLS servers, and those it was told not to trust. Read
//! here on macOS and Windows: `rustls-native-certs` also takes certificates trusted for something
//! else or for one host only, and those on Windows' Untrusted list.

use rustls::RootCertStore;
use rustls::pki_types::CertificateDer;

/// What the system's store says. Empty when it cannot be read: the bundled certificates stay.
#[derive(Default)]
pub(super) struct Store {
    pub trusted: Vec<CertificateDer<'static>>,
    pub denied: Vec<CertificateDer<'static>>,
}

impl Store {
    pub(super) fn system() -> Self {
        os::store().unwrap_or_default()
    }

    /// `bundled` with the trusted authorities, without anything denied.
    pub(super) fn add_to(self, mut bundled: RootCertStore) -> RootCertStore {
        let mut denied = RootCertStore::empty();
        denied.add_parsable_certificates(self.denied.iter().cloned());
        bundled.roots.retain(|root| {
            !denied.roots.iter().any(|d| {
                d.subject == root.subject
                    && d.subject_public_key_info == root.subject_public_key_info
            })
        });
        let trusted = self.trusted.into_iter();
        bundled.add_parsable_certificates(
            trusted.filter(|cert| is_authority(cert) && !self.denied.contains(cert)),
        );
        bundled
    }
}

/// Whether a certificate may sign others (basic constraints, `cA`). rustls does not ask this of a
/// root, so a server's own trusted certificate could sign for any host.
fn is_authority(der: &[u8]) -> bool {
    basic_constraints(der).unwrap_or(false)
}

fn basic_constraints(mut der: &[u8]) -> Option<bool> {
    const BASIC_CONSTRAINTS: [u8; 3] = [0x55, 0x1d, 0x13];
    let mut certificate = element(&mut der)?.1;
    let mut fields = element(&mut certificate)?.1;
    let extensions = std::iter::from_fn(|| element(&mut fields)).find(|(tag, _)| *tag == 0xa3);
    let mut extensions = element(&mut extensions?.1)?.1;
    while let Some((_, mut extension)) = element(&mut extensions) {
        if element(&mut extension)?.1 != BASIC_CONSTRAINTS {
            continue;
        }
        // "critical" may stand before the value.
        let mut value = std::iter::from_fn(|| element(&mut extension)).last()?.1;
        let (tag, ca) = element(&mut element(&mut value)?.1)?;
        return Some(tag == 0x01 && ca != [0]);
    }
    None
}

/// Takes the next DER element off `rest`: its tag and content.
fn element<'a>(rest: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
    let (&[tag, first], mut after) = rest.split_first_chunk()?;
    let mut len = usize::from(first);
    if first >= 0x80 {
        let (bytes, content) = after.split_at_checked(usize::from(first & 0x7f))?;
        if bytes.len() > 4 {
            return None;
        }
        len = bytes.iter().fold(0, |n, b| n << 8 | usize::from(*b));
        after = content;
    }
    let (content, next) = after.split_at_checked(len)?;
    *rest = next;
    Some((tag, content))
}

/// One entry of a certificate's macOS trust settings.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy)]
struct Setting {
    /// For TLS servers, or for everything.
    tls: bool,
    /// For one host, one app or a use other than signing certificates only.
    limited: bool,
    /// `kSecTrustSettingsResult`; when missing it means "trust as a root".
    result: Option<i64>,
}

/// Whether one domain's settings trust (`true`) or deny a certificate for any TLS server; `None`
/// leaves it to the next domain. A denial counts even when limited, to be on the safe side.
#[cfg(any(target_os = "macos", test))]
fn verdict(settings: &[Setting]) -> Option<bool> {
    const TRUST_ROOT: i64 = 1;
    const TRUST_AS_ROOT: i64 = 2;
    const DENY: i64 = 3;
    let has = |wanted: &[i64], limited: bool| {
        settings.iter().any(|s| {
            s.tls && (limited || !s.limited) && wanted.contains(&s.result.unwrap_or(TRUST_ROOT))
        })
    };
    if has(&[DENY], true) {
        Some(false)
    } else if settings.is_empty() || has(&[TRUST_ROOT, TRUST_AS_ROOT], false) {
        Some(true)
    } else {
        None
    }
}

/// The store from each certificate's settings, the most specific domain first: the first with a
/// verdict decides.
#[cfg(any(target_os = "macos", test))]
fn decide(found: impl IntoIterator<Item = (Vec<u8>, Vec<Setting>)>) -> Store {
    let mut verdicts = std::collections::HashMap::new();
    for (der, settings) in found {
        if let Some(trusted) = verdict(&settings) {
            verdicts.entry(der).or_insert(trusted);
        }
    }
    let mut store = Store::default();
    for (der, trusted) in verdicts {
        let list = if trusted {
            &mut store.trusted
        } else {
            &mut store.denied
        };
        list.push(der.into());
    }
    store
}

#[cfg(target_os = "macos")]
mod os {
    use std::ptr;

    use security_framework_sys::base::{SecPolicyRef, errSecNoTrustSettings, errSecSuccess};
    use security_framework_sys::certificate::{SecCertificateCopyData, kSecPolicyAppleSSL};
    use security_framework_sys::trust_settings::*;
    use system_configuration::core_foundation::array::{CFArray, CFArrayRef};
    use system_configuration::core_foundation::base::{CFType, CFTypeRef, TCFType};
    use system_configuration::core_foundation::data::CFData;
    use system_configuration::core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
    use system_configuration::core_foundation::number::CFNumber;
    use system_configuration::core_foundation::string::CFString;

    use super::{Setting, Store};

    // SAFETY: declared as in SecPolicy.h; the framework is linked by security-framework-sys.
    unsafe extern "C" {
        fn SecPolicyCopyProperties(policy: SecPolicyRef) -> CFDictionaryRef;
    }

    type Dictionary = CFDictionary<CFString, CFType>;

    /// None if a domain cannot be read: it may hold a denial.
    pub(super) fn store() -> Option<Store> {
        let mut found = Vec::new();
        for domain in [
            kSecTrustSettingsDomainUser,
            kSecTrustSettingsDomainAdmin,
            kSecTrustSettingsDomainSystem,
        ] {
            let mut list: CFArrayRef = ptr::null();
            // SAFETY: `list` takes an array that is then ours.
            let status = unsafe { SecTrustSettingsCopyCertificates(domain, &mut list) };
            if status == errSecNoTrustSettings {
                continue;
            }
            if status != errSecSuccess || list.is_null() {
                return None;
            }
            // SAFETY: not null, and ours.
            let certificates = unsafe { CFArray::<CFType>::wrap_under_create_rule(list) };
            found.extend(certificates.iter().filter_map(|c| read(&c, domain)));
        }
        Some(super::decide(found))
    }

    /// A certificate and its settings in `domain`; None if either cannot be read.
    fn read(
        certificate: &CFType,
        domain: SecTrustSettingsDomain,
    ) -> Option<(Vec<u8>, Vec<Setting>)> {
        let certificate = certificate.as_CFTypeRef().cast_mut().cast();
        let mut list: CFArrayRef = ptr::null();
        // SAFETY: `certificate` is a SecCertificate its array keeps alive; what is copied is ours.
        let (der, settings) = unsafe {
            let der = SecCertificateCopyData(certificate);
            if der.is_null() {
                return None;
            }
            let der = CFData::wrap_under_create_rule(der);
            let status = SecTrustSettingsCopyTrustSettings(certificate, domain, &mut list);
            if status != errSecSuccess || list.is_null() {
                return None;
            }
            (der, CFArray::<Dictionary>::wrap_under_create_rule(list))
        };
        let settings = settings.iter().map(|s| setting(&s)).collect();
        Some((der.bytes().to_vec(), settings))
    }

    fn setting(entry: &Dictionary) -> Setting {
        const USE_SIGN_CERT: i64 = 8;
        // The keys are macros in SecTrustSettings.h, so no symbols.
        let get = |key: &str| entry.find(CFString::new(key)).map(|v| v.clone());
        let number = |key: &str| get(key)?.downcast::<CFNumber>()?.to_i64();
        let policy = get("kSecTrustSettingsPolicy");
        // Not documented, but it tells servers from clients, which the policy does not.
        let name = get("kSecTrustSettingsPolicyName").and_then(|n| n.downcast::<CFString>());
        let tls = match (name, policy) {
            (Some(name), _) => name == CFString::from_static_string("sslServer"),
            (None, Some(policy)) => is_ssl(&policy),
            (None, None) => true,
        };
        let limited = get("kSecTrustSettingsPolicyString").is_some()
            || get("kSecTrustSettingsApplication").is_some()
            || number("kSecTrustSettingsKeyUsage").is_some_and(|u| u & USE_SIGN_CERT == 0);
        Setting {
            tls,
            limited,
            result: number("kSecTrustSettingsResult"),
        }
    }

    fn is_ssl(policy: &CFType) -> bool {
        // SAFETY: the value of `kSecTrustSettingsPolicy` is a SecPolicy; the copy is ours.
        unsafe {
            let properties = SecPolicyCopyProperties(policy.as_CFTypeRef().cast_mut().cast());
            if properties.is_null() {
                return false;
            }
            let properties = Dictionary::wrap_under_create_rule(properties);
            let ssl: CFTypeRef = kSecPolicyAppleSSL.cast();
            properties
                .find(CFString::from_static_string("SecPolicyOid"))
                .is_some_and(|oid| *oid == CFType::wrap_under_get_rule(ssl))
        }
    }

    #[cfg(test)]
    mod tests {
        use security_framework_sys::policy::{SecPolicyCreateBasicX509, SecPolicyCreateSSL};

        use super::*;

        #[test]
        fn a_setting_is_read_with_its_limits() {
            // SAFETY: both make a policy that is ours.
            let (ssl, basic) = unsafe {
                (
                    CFType::wrap_under_create_rule(SecPolicyCreateSSL(1, ptr::null()).cast()),
                    CFType::wrap_under_create_rule(SecPolicyCreateBasicX509().cast()),
                )
            };
            let text = |t: &str| CFString::new(t).as_CFType();
            let number = |n: i64| CFNumber::from(n).as_CFType();
            let read = |entries: &[(&str, CFType)]| {
                let entries: Vec<_> = entries
                    .iter()
                    .map(|(k, v)| (CFString::new(k), v.clone()))
                    .collect();
                let s = setting(&CFDictionary::from_CFType_pairs(&entries));
                (s.tls, s.limited, s.result)
            };
            let policy = "kSecTrustSettingsPolicy";
            let name = "kSecTrustSettingsPolicyName";
            let usage = "kSecTrustSettingsKeyUsage";
            assert_eq!(read(&[]), (true, false, None));
            assert_eq!(read(&[(policy, ssl.clone())]), (true, false, None));
            assert_eq!(read(&[(policy, basic)]), (false, false, None));
            assert_eq!(read(&[(name, text("sslServer"))]), (true, false, None));
            let client = [(policy, ssl), (name, text("sslClient"))];
            assert_eq!(read(&client), (false, false, None));
            let host = [
                ("kSecTrustSettingsPolicyString", text("one.test")),
                ("kSecTrustSettingsResult", number(3)),
            ];
            assert_eq!(read(&host), (true, true, Some(3)));
            assert_eq!(read(&[(usage, number(1))]), (true, true, None));
            // Any use.
            assert_eq!(read(&[(usage, number(0xffff_ffff))]), (true, false, None));
        }
    }
}

#[cfg(windows)]
mod os {
    use rustls::pki_types::CertificateDer;
    use schannel::cert_context::ValidUses;
    use schannel::cert_store::{CertStore, CertStoreBuilder};

    use super::Store;

    const SERVER_AUTH: &str = "1.3.6.1.5.5.7.3.1";

    /// The user's stores: they contain the machine's, with what group policy and the company's
    /// directory put there. None if either cannot be read. A certificate that is odd is left out.
    pub(super) fn store() -> Option<Store> {
        let open = |name: &str| {
            let mut store = CertStoreBuilder::new();
            store.read_only().open_current_user(name).ok()
        };
        let (roots, untrusted) = (open("ROOT")?, open("Disallowed")?);
        Some(Store {
            trusted: certificates(&roots, true),
            denied: certificates(&untrusted, false),
        })
    }

    fn certificates(store: &CertStore, usable: bool) -> Vec<CertificateDer<'static>> {
        let certs = store.certs().filter(|cert| {
            let servers = || match cert.valid_uses() {
                Ok(ValidUses::All) => true,
                Ok(ValidUses::Oids(uses)) => uses.iter().any(|u| u == SERVER_AUTH),
                Err(_) => false,
            };
            !usable || (servers() && cert.is_time_valid().unwrap_or(false))
        });
        certs.map(|c| c.to_der().to_vec().into()).collect()
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod os {
    /// The distribution's bundle, or what `SSL_CERT_FILE` and `SSL_CERT_DIR` name.
    pub(super) fn store() -> Option<super::Store> {
        Some(super::Store {
            trusted: rustls_native_certs::load_native_certs().certs,
            denied: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair};

    use super::*;

    const ANY: Setting = Setting {
        tls: true,
        limited: false,
        result: None,
    };
    const DENY: Setting = Setting {
        result: Some(3),
        ..ANY
    };
    const UNSPECIFIED: Setting = Setting {
        result: Some(4),
        ..ANY
    };
    const ONE_HOST: Setting = Setting {
        limited: true,
        ..ANY
    };
    const CODE_SIGNING: Setting = Setting { tls: false, ..ANY };

    #[test]
    fn only_trust_for_any_tls_server_counts() {
        let as_root = Setting {
            result: Some(2),
            ..ANY
        };
        let odd = Setting {
            result: Some(0),
            ..ANY
        };
        for (settings, expected) in [
            (&[][..], Some(true)),
            (&[ANY], Some(true)),
            (&[as_root], Some(true)),
            (&[CODE_SIGNING, UNSPECIFIED, ANY], Some(true)),
            (&[CODE_SIGNING], None),
            (&[UNSPECIFIED], None),
            (&[ONE_HOST], None),
            (&[odd], None),
            (&[ANY, DENY], Some(false)),
            (
                &[
                    ANY,
                    Setting {
                        limited: true,
                        ..DENY
                    },
                ],
                Some(false),
            ),
            (&[Setting { tls: false, ..DENY }], None),
        ] {
            assert_eq!(verdict(settings), expected);
        }
    }

    #[test]
    fn the_most_specific_domain_with_a_verdict_decides() {
        let cert = |name: &str| name.as_bytes().to_vec();
        let store = decide([
            // The user's.
            (cert("denied by user"), vec![DENY]),
            (cert("trusted by user"), vec![ANY]),
            (cert("left open by user"), vec![UNSPECIFIED]),
            (cert("code"), vec![CODE_SIGNING]),
            // The administrator's.
            (cert("denied by user"), vec![]),
            (cert("trusted by user"), vec![DENY]),
            (cert("left open by user"), vec![ANY]),
        ]);
        let names = |list: &[CertificateDer]| {
            let mut names: Vec<_> = list
                .iter()
                .map(|c| String::from_utf8(c.to_vec()).unwrap())
                .collect();
            names.sort();
            names
        };
        assert_eq!(
            names(&store.trusted),
            ["left open by user", "trusted by user"]
        );
        assert_eq!(names(&store.denied), ["denied by user"]);
    }

    #[test]
    fn only_a_certificate_authority_signs_for_others() {
        let made = |is_ca: IsCa| {
            let mut params = CertificateParams::new(vec!["a.test".to_owned()]).unwrap();
            params.is_ca = is_ca;
            let key = KeyPair::generate().unwrap();
            params.self_signed(&key).unwrap().der().clone()
        };
        let ca = made(IsCa::Ca(BasicConstraints::Unconstrained));
        assert!(is_authority(&ca));
        assert!(is_authority(&made(IsCa::Ca(
            BasicConstraints::Constrained(0)
        ))));
        assert!(!is_authority(&made(IsCa::ExplicitNoCa)));
        assert!(!is_authority(&made(IsCa::NoCa)));
        for end in 0..ca.len() {
            assert!(!is_authority(&ca[..end]), "cut at {end}");
        }
        assert!(!is_authority(&[0x30, 0x84, 0xff, 0xff, 0xff, 0xff]));
    }
}
