use embed_manifest::{embed_manifest, new_manifest};
use shipfitter::{
	build::{configure_file, embed_commit_info, target_profile_dir},
	docs::{Page, convert},
};

fn main() {
	// The updater tells builds apart by commit.
	embed_commit_info("HOLLYLAND_CONTROL");
	if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
		embed_manifest(new_manifest("HollylandControl")).expect("embed manifest");
	}
	// The installer script and the manual go next to the executable, where packaging finds them.
	if let Some(target_dir) = target_profile_dir() {
		configure_file("hollyland-control.iss.in".as_ref(), &target_dir.join("hollyland-control.iss"), &[])
			.expect("write the installer script");
		convert("doc/readme.md".as_ref(), &target_dir.join("readme.html"), &Page { lang: "en", ..Page::default() })
			.expect("convert the user manual");
	}
	println!("cargo:rerun-if-changed=doc");
	println!("cargo:rerun-if-changed=hollyland-control.iss.in");
	println!("cargo:rerun-if-changed=build.rs");
}
