// SPDX-License-Identifier: GPL-3.0-or-later
//! On Windows, the Car Droid icon and the program's name go into the .exe.

fn main() {
    cardroid_brand::desktop::embed_windows_icon("Car Droid car emulator");
}
