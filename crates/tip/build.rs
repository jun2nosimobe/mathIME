//! 同じソースからは、同じ DLL ができるようにする。変わっていなければ、登録し直さなくて済む。

fn main() {
    println!("cargo:rustc-link-arg-cdylib=/Brepro");
}
