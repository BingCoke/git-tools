fn main() {
    // Windows 系统库链接
    #[cfg(windows)]
    {
        println!("cargo:rustc-link-lib=advapi32");
        println!("cargo:rustc-link-lib=crypt32");
    }
}
