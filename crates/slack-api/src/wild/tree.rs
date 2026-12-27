//! How much two decoded values differ, counted in fields that say something. Works on their
//! pretty `Debug`, so it covers every type without a line of code per field.

/// A line of the output, and the lines inside its brackets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Node {
    head: String,
    kids: Vec<Node>,
}

impl Node {
    pub(super) fn parse(debug: &str) -> Node {
        let mut open = vec![Node::leaf("")];
        for line in debug.lines() {
            let line = line.trim().trim_end_matches(',');
            if matches!(line, "}" | "]" | ")") {
                let done = open.pop().expect("an open bracket");
                open.last_mut().expect("its parent").kids.push(done);
            } else if line.ends_with(['{', '[', '(']) {
                open.push(Node::leaf(line));
            } else {
                open.last_mut()
                    .expect("a parent")
                    .kids
                    .push(Node::leaf(line));
            }
        }
        assert_eq!(open.len(), 1, "every bracket is closed");
        open.remove(0)
    }

    fn leaf(head: &str) -> Node {
        Node {
            head: head.to_owned(),
            kids: Vec::new(),
        }
    }

    /// The field name or map key, empty for a list entry.
    fn key(&self) -> &str {
        self.head.split_once(": ").map_or("", |(key, _)| key)
    }

    fn value(&self) -> &str {
        self.head.split_once(": ").map_or(&self.head, |(_, v)| v)
    }

    fn is_map(&self) -> bool {
        matches!(self.value(), "{" | "Object {")
    }

    /// The fields in it that are set.
    pub(super) fn weight(&self) -> usize {
        if !self.kids.is_empty() {
            return self.kids.iter().map(Node::weight).sum::<usize>().max(1);
        }
        let unset = ["None", "false", "0", "\"\"", "[]", "{}", "Null"];
        usize::from(!unset.contains(&self.value()))
    }

    /// JSON kept as Slack sent it.
    fn is_raw(&self) -> bool {
        let v = self.value();
        let kinds = ["String(", "Number(", "Bool(", "Array [", "Object {"];
        kinds.iter().any(|k| v.starts_with(k))
    }

    /// The set fields that differ between `self` and `got`. Raw JSON is as wild as it was sent
    /// and counts only when `raw`.
    pub(super) fn loss(&self, got: &Node, raw: bool) -> usize {
        if self == got || (!raw && self.is_raw() && got.is_raw()) {
            return 0;
        }
        if self.head != got.head || self.kids.is_empty() || got.kids.is_empty() {
            return self.weight().max(got.weight());
        }
        let value = self.value();
        if value.ends_with('[') || self.is_map() {
            return self.list_loss(got, raw);
        }
        if self.kids.len() != got.kids.len() {
            return self.weight().max(got.weight());
        }
        self.kids
            .iter()
            .zip(&got.kids)
            .map(|(a, b)| a.loss(b, raw))
            .sum()
    }

    /// The cheapest way to turn one list into the other, in order.
    fn list_loss(&self, got: &Node, raw: bool) -> usize {
        // A map prints in any order.
        let sorted = |n: &Node| {
            let mut kids: Vec<Node> = n.kids.clone();
            if self.is_map() {
                kids.sort_by(|a, b| a.key().cmp(b.key()));
            }
            kids
        };
        let (a, b) = (sorted(self), sorted(got));
        let start = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
        let (a, b) = (&a[start..], &b[start..]);
        let ends = a.iter().rev().zip(b.iter().rev());
        let end = ends.take_while(|(a, b)| a == b).count();
        let (a, b) = (&a[..a.len() - end], &b[..b.len() - end]);
        // The cost of the entries of `b` so far, after each entry of `a`.
        let mut costs: Vec<usize> = vec![0];
        costs.extend(b.iter().scan(0, |sum, n| {
            *sum += n.weight();
            Some(*sum)
        }));
        for x in a {
            let mut next = vec![costs[0] + x.weight()];
            for (i, y) in b.iter().enumerate() {
                let changed = costs[i] + x.loss(y, raw);
                let gone = costs[i + 1] + x.weight();
                let added = next[i] + y.weight();
                next.push(changed.min(gone).min(added));
            }
            costs = next;
        }
        costs[b.len()]
    }
}

#[test]
fn a_loss_is_counted_in_set_fields() {
    #[derive(Debug)]
    #[allow(dead_code)] // Read through Debug.
    struct Item(&'static str, Option<u8>, Vec<&'static str>);
    let loss = |a: Vec<Item>, b: Vec<Item>| {
        let node = |v: &Vec<Item>| Node::parse(&format!("{v:#?}"));
        node(&a).loss(&node(&b), true)
    };
    let all = || vec![Item("a {", Some(1), vec!["x"]), Item("b", None, vec![])];
    assert_eq!(loss(all(), all()), 0);
    assert_eq!(loss(all(), all().split_off(1)), 3);
    assert_eq!(loss(all(), all().into_iter().take(1).collect()), 1);
    let odd = vec![Item("a {", None, vec!["x"]), Item("b", None, vec![])];
    assert_eq!(loss(all(), odd), 1);
    let mut turned = all();
    turned.reverse();
    assert_eq!(loss(all(), turned), 2);
}
