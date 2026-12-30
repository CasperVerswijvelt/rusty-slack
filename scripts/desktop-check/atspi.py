"""Reads the app's accessibility tree over AT-SPI.

dump                prints every node: role, name, states, bounds on screen.
find ROLE NAME      prints "x y # role name", the middle of the last showing node whose role
                    and name match the two regexes (the newest message); exit 1 when none does.
"""
import re
import sys

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

CONTROLS = {"push button", "button", "toggle button", "check box", "radio button", "menu item",
            "entry", "text", "link", "list item", "page tab", "slider", "combo box", "switch"}
STATES = ["focusable", "focused", "selected", "checked", "expanded", "enabled", "showing"]


def walk(node, depth=0):
    if node is None or depth > 30:
        return
    yield depth, node
    for i in range(min(node.get_child_count(), 300)):
        yield from walk(node.get_child_at_index(i), depth + 1)


def apps():
    desktop = Atspi.get_desktop(0)
    for i in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(i)
        if app and re.search("rusty", f"{app.get_name()}", re.I):
            yield app


def read(node):
    states = node.get_state_set()
    on = [s for s in STATES if states.contains(getattr(Atspi.StateType, s.upper()))]
    try:
        r = node.get_component_iface().get_extents(Atspi.CoordType.SCREEN)
        box = (r.x, r.y, r.width, r.height)
    except Exception:
        box = None
    return node.get_role_name(), node.get_name() or "", on, box


def main(args):
    found = list(apps())
    if not found:
        sys.exit("the app is not on the accessibility bus")
    match = None
    for app in found:
        for depth, node in walk(app):
            try:
                role, name, on, box = read(node)
            except Exception as error:  # A node can go while the tree is read.
                print(f"{'  ' * depth}(gone: {error})", file=sys.stderr)
                continue
            if args[0] == "dump":
                bare = " UNNAMED" if role in CONTROLS and not name else ""
                print(f"{'  ' * depth}{role} {name!r} {','.join(on)} {box}{bare}")
            elif (box and box[2] > 0 and box[3] > 0 and "showing" in on
                  and re.search(args[1], role) and re.search(args[2], name)):
                match = (box[0] + box[2] // 2, box[1] + box[3] // 2, "#", role, repr(name))
    if args[0] == "find":
        if not match:
            sys.exit(1)
        print(*match)


main(sys.argv[1:])
