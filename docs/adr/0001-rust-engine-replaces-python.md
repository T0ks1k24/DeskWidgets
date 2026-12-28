# The Rust engine replaces the Python one

DeskWidgets 4.0.0 is rewritten from Python to Rust, so that the app is one self-contained executable
with no Python, Cairo or GTK to install, and one codebase serves Linux and Windows. This was not done
for speed: the Python 3.x engine had already been optimised, and `v3-python` is kept as its archive.
Widgets stay in Lua with the same API, so widgets written by users keep working.

It is a single crate on purpose: at this size, module boundaries are enough and a workspace of several
crates would add ceremony without benefit.
