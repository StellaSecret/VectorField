#!/bin/sh
# Checks every screen for buttons or text that leave the window or cover each other. Needs a display; without one,
# run it under a virtual display: `xvfb-run -s "-screen 0 1280x800x24" scripts/check_layout.sh`.
# Set LAYOUT_SHOTS=<existing directory> to also save a picture of each screen.
exec cargo run --release --locked --features layout-check --bin vfield
