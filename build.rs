fn main() {
    // rust-i18n reads these catalogs during macro expansion.
    println!("cargo:rerun-if-changed=locales");
}
