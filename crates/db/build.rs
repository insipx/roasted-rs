fn main() {
    println!("cargo::rerun-if-changed=../db-schema/migrations");
}
