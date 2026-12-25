// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything of Omaremote that isn't the window: the infrared codes, the
//! code pack, finding the right remote for a device, the saved remotes and
//! the transmitter. No GTK here, so it is all unit tested.

pub mod find;
pub mod flipper;
pub mod keys;
pub mod pack;
pub mod send;
pub mod signal;
pub mod store;
