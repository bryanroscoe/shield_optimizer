"""Make every symlink in an extracted AppImage resolve inside it.

Tauri's bundler links `.DirIcon` to the icon by its absolute build path
(`/home/runner/work/.../ATV Optimizer.AppDir/ATV Optimizer.png`), which exists
only on the CI runner. AppImage managers that read `.DirIcon` (AppManager,
#457) then fail with "Symlink target not found" and show no icon.

Usage: python3 appdir_symlinks.py <squashfs-root>

Rewrites each absolute link that points into a `*.AppDir` as a relative link
to the same file in the tree, then checks that every link resolves to an
existing path inside the tree. Prints the number of links rewritten; exits 1,
naming each offender, if any link would still be broken.
"""

import os
import sys


class LinkError(Exception):
    pass


def _inside(root, path):
    return path == root or path.startswith(root + os.sep)


def _links(root):
    for directory, dirs, files in os.walk(root):
        for name in dirs + files:
            path = os.path.join(directory, name)
            if os.path.islink(path):
                yield path


def relink(root):
    """Rewrite absolute AppDir links under root; return the paths changed."""
    root = os.path.realpath(root)
    changed = []
    for link in sorted(_links(root)):
        target = os.readlink(link)
        if not os.path.isabs(target):
            continue
        parts = target.split("/")
        appdirs = [i for i, part in enumerate(parts) if part.endswith(".AppDir")]
        if not appdirs:
            continue
        inner = "/".join(parts[appdirs[-1] + 1:])
        destination = os.path.normpath(os.path.join(root, inner))
        if not inner or not _inside(root, destination):
            continue
        os.unlink(link)
        os.symlink(os.path.relpath(destination, os.path.dirname(link)), link)
        changed.append(link)
    return changed


def broken(root):
    """Links that are absolute, dangle, or resolve outside root."""
    root = os.path.realpath(root)
    bad = []
    for link in sorted(_links(root)):
        target = os.readlink(link)
        resolved = os.path.realpath(link)
        if os.path.isabs(target) or not _inside(root, resolved) or not os.path.exists(resolved):
            bad.append((os.path.relpath(link, root), target))
    return bad


def main(argv):
    if len(argv) != 2 or not os.path.isdir(argv[1]):
        print("usage: appdir_symlinks.py <squashfs-root>", file=sys.stderr)
        return 2
    root = os.path.realpath(argv[1])
    changed = relink(root)
    for link in changed:
        print(f"relinked {os.path.relpath(link, root)} -> {os.readlink(link)}", file=sys.stderr)
    bad = broken(root)
    for link, target in bad:
        print(f"broken symlink: {link} -> {target}", file=sys.stderr)
    if bad:
        return 1
    print(len(changed))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
