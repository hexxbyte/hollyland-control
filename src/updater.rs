//! Offers the newer build from the `latest` GitHub release, which CI replaces on every push.

use std::sync::Arc;

use ship_shape::{
	InstallKind, UpdateChannel, UpdaterConfig,
	ui::{CheckTrigger, run_update_check},
};
use wxdragon::prelude::*;

use crate::config::home;

const GITHUB_REPO: &str = "hexxbyte/hollyland-control";
/// The public half of the key that signs releases. `xtask release` signs with the secret half.
const MINISIGN_KEY: &str = "RWRJkFdFWUayDn5Sce3dzPO/JeBsI0q/t3m1guDFAbEJlRyW1jml+eny";

// Must match the suffix `xtask` gives the assets, as in `hollyland-control-x64.zip`.
#[cfg(target_arch = "aarch64")]
const ASSET_SUFFIX: &str = "-arm64";
#[cfg(not(target_arch = "aarch64"))]
const ASSET_SUFFIX: &str = "-x64";

/// Checks for a newer build. A `silent` check, such as the one at startup, only says anything when there is one.
pub fn check(parent: &Frame, silent: bool) {
	let kind =
		if home().kind() == homeport::InstallKind::Installed { InstallKind::Installer } else { InstallKind::Portable };
	let config = UpdaterConfig::new(
		GITHUB_REPO,
		"hollyland-control",
		"Hollyland Control",
		MINISIGN_KEY,
		env!("HOLLYLAND_CONTROL_SHORT_HASH"),
	)
	.with_commit(env!("HOLLYLAND_CONTROL_COMMIT_HASH"))
	.with_install_kind(kind)
	.with_user_agent(concat!("HollylandControl/", env!("HOLLYLAND_CONTROL_SHORT_HASH")))
	.with_asset_suffix(ASSET_SUFFIX);
	let trigger = if silent { CheckTrigger::Automatic } else { CheckTrigger::Manual };
	// ship-shape calls a rolling release its dev channel.
	run_update_check(Arc::new(config), parent, UpdateChannel::Dev, trigger);
}
