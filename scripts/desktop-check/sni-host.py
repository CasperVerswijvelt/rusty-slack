"""A minimal StatusNotifierWatcher and host, for the tray steps.

serve     owns org.kde.StatusNotifierWatcher until killed; a host is always registered.
ready     exit 0 once the watcher is on the bus.
menu      prints the registered item's title and menu labels.
activate  clicks the registered item.
"""
import sys

from gi.repository import Gio, GLib

NAME = "org.kde.StatusNotifierWatcher"
PATH = "/StatusNotifierWatcher"
XML = f"""<node><interface name="{NAME}">
  <method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method>
  <method name="RegisterStatusNotifierHost"><arg type="s" direction="in"/></method>
  <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
  <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
  <property name="ProtocolVersion" type="i" access="read"/>
  <signal name="StatusNotifierItemRegistered"><arg type="s"/></signal>
  <signal name="StatusNotifierHostRegistered"/>
</interface></node>"""

bus = Gio.bus_get_sync(Gio.BusType.SESSION)


def call(dest, path, iface, method, args=None):
    reply = bus.call_sync(dest, path, iface, method, args, None, 0, 5000, None)
    return reply.unpack()


def items():
    args = GLib.Variant("(ss)", (NAME, "RegisteredStatusNotifierItems"))
    return call(NAME, PATH, "org.freedesktop.DBus.Properties", "Get", args)[0]


def serve():
    registered = []

    def method(conn, sender, path, iface, name, args, invocation):
        if name == "RegisterStatusNotifierItem":
            item = args.unpack()[0]
            registered.append(sender if item.startswith("/") else item)
            print("item", registered[-1], flush=True)
            conn.emit_signal(None, PATH, NAME, "StatusNotifierItemRegistered",
                             GLib.Variant("(s)", (registered[-1],)))
        invocation.return_value(None)

    def prop(conn, sender, path, iface, name):
        if name == "RegisteredStatusNotifierItems":
            return GLib.Variant("as", registered)
        if name == "ProtocolVersion":
            return GLib.Variant("i", 0)
        return GLib.Variant("b", True)

    node = Gio.DBusNodeInfo.new_for_xml(XML)
    bus.register_object(PATH, node.interfaces[0], method, prop, None)
    Gio.bus_own_name_on_connection(bus, NAME, Gio.BusNameOwnerFlags.NONE, None, None)
    GLib.MainLoop().run()


def labels(node):
    _, props, children = node
    found = [props["label"]] if "label" in props else []
    for child in children:
        found += labels(child)
    return found


def main(command):
    if command == "serve":
        return serve()
    if command == "ready":
        items()
        return None
    registered = items()
    if not registered:
        sys.exit("no item registered")
    item = registered[-1]
    if command == "activate":
        call(item, "/StatusNotifierItem", "org.kde.StatusNotifierItem", "Activate",
             GLib.Variant("(ii)", (0, 0)))
    else:
        layout = call(item, "/MenuBar", "com.canonical.dbusmenu", "GetLayout",
                      GLib.Variant("(iias)", (0, -1, [])))[1]
        print(f"{len(registered)} item, menu: {' | '.join(labels(layout))}")
    return None


main(sys.argv[1])
