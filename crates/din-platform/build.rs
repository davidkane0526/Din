//! 构建期通过 CMake 编译并静态链接 `third_party/DKMaterial`（C++20）。

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    #[cfg(target_os = "windows")]
    {
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            build_and_link_dkmaterial();
        }
    }
}

#[cfg(target_os = "windows")]
fn build_and_link_dkmaterial() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let dk_dir = manifest_dir.join("../../third_party/DKMaterial");
    assert!(
        dk_dir.join("CMakeLists.txt").is_file(),
        "未找到 third_party/DKMaterial 子模块，请先执行 git submodule update --init --recursive"
    );

    println!("cargo:rerun-if-env-changed=DKMATERIAL_CMAKE");
    println!(
        "cargo:rerun-if-changed={}",
        dk_dir.join("CMakeLists.txt").display()
    );
    emit_rerun_for_dir(&dk_dir.join("include/DKMaterial"));
    emit_rerun_for_dir(&dk_dir.join("src"));
    emit_rerun_for_dir(&dk_dir.join("adapters"));
    let native_dir = manifest_dir.join("native");
    emit_rerun_for_dir(&native_dir);

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "ARM64",
        Ok("x86") => "Win32",
        _ => "x64",
    };

    // Rust 在 Windows MSVC 下始终链接 Release CRT（即便 debug / cargo test），
    // 因此 DKMaterial 也必须固定使用 Release 配置与匹配的 MSVC 运行时库。
    let target_features = std::env::var("CARGO_CFG_TARGET_FEATURE").unwrap_or_default();
    let crt = if target_features.split(',').any(|f| f == "crt-static") {
        "MultiThreaded"
    } else {
        "MultiThreadedDLL"
    };

    let lib = out_dir.join("DKMaterial.lib");
    // clippy、test 与 release 用的都是同一份 Release 库，放在 target 下共用，只编译一次。
    let shared = target_dir(&out_dir)
        .unwrap_or(&out_dir)
        .join(format!("dkmaterial/{arch}-{crt}"));
    std::fs::create_dir_all(&shared).unwrap();
    // 不同 profile 的构建可能同时进行，排队使用共用目录；函数返回时自动解锁。
    let lock = std::fs::File::create(shared.join("build.lock")).unwrap();
    lock.lock().expect("锁定 DKMaterial 构建目录失败");

    let built = shared.join("DKMaterial.lib");
    let stamp = shared.join("DKMaterial.stamp");
    let key = source_key(&[
        dk_dir.join("CMakeLists.txt"),
        dk_dir.join("include/DKMaterial"),
        dk_dir.join("src"),
        dk_dir.join("adapters"),
        native_dir.clone(),
        manifest_dir.join("build.rs"),
    ]);
    // 按内容而不是修改时间判断：CI 每次重新检出后修改时间都会变。
    if !built.is_file() || std::fs::read_to_string(&stamp).ok().as_deref() != Some(&key) {
        let _ = std::fs::remove_file(&stamp);
        build_dkmaterial(&dk_dir, &native_dir, &shared.join("build"), arch, crt);
        std::fs::copy(shared.join("build/Release/DKMaterial.lib"), &built)
            .expect("编译产物缺失: DKMaterial.lib");
        std::fs::write(&stamp, &key).unwrap();
    }
    std::fs::copy(&built, &lib).expect("复制 DKMaterial.lib 失败");
    link_dkmaterial(&out_dir);
}

/// `OUT_DIR` 所在的 target 目录，Cargo 会在其中放 `CACHEDIR.TAG`。
#[cfg(target_os = "windows")]
fn target_dir(out_dir: &Path) -> Option<&Path> {
    out_dir
        .ancestors()
        .find(|dir| dir.join("CACHEDIR.TAG").is_file())
}

/// 源码内容的指纹，目录只看直属文件（DKMaterial 没有子目录）。
#[cfg(target_os = "windows")]
fn source_key(paths: &[PathBuf]) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let mut files = Vec::new();
    for path in paths {
        if let Ok(entries) = std::fs::read_dir(path) {
            files.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_file()));
        } else {
            files.push(path.clone());
        }
    }
    files.sort();
    let mut hasher = DefaultHasher::new();
    for file in files {
        file.file_name().hash(&mut hasher);
        std::fs::read(&file).unwrap_or_default().hash(&mut hasher);
    }
    format!("{:016x}", hasher.finish())
}

#[cfg(target_os = "windows")]
fn build_dkmaterial(dk_dir: &Path, native_dir: &Path, build_dir: &Path, arch: &str, crt: &str) {
    let cmake = find_cmake_exe().unwrap_or_else(|| {
        panic!("未找到满足版本 >= 3.20 的 CMake，请安装 CMake >= 3.20 或 Visual Studio CMake 组件")
    });

    let cfg_status = Command::new(&cmake)
        .arg("-S")
        .arg(dk_dir)
        .arg("-B")
        .arg(build_dir)
        .arg("-A")
        .arg(arch)
        .arg(format!("-DCMAKE_MSVC_RUNTIME_LIBRARY={crt}"))
        // 体积优先：/O1 按大小优化，/Gy /Gw 让链接器按函数和数据裁掉没用到的部分，
        // /GR- 去掉 DKMaterial 用不到的 RTTI 类型信息。
        // DKMaterial 只在创建和更新材质时运行，不在逐帧路径上，速度差别可以忽略。
        .arg("-DCMAKE_CXX_FLAGS_RELEASE=/O1 /Ob1 /DNDEBUG /Gy /Gw /GR-")
        .arg("-DDKMATERIAL_BUILD_STATIC=ON")
        .arg("-DDKMATERIAL_BUILD_SHARED=OFF")
        .arg("-DDKMATERIAL_BUILD_TESTS=OFF")
        .arg("-DDKMATERIAL_BUILD_EXAMPLES=OFF")
        .arg("-DDKMATERIAL_INSTALL=OFF")
        .arg(format!(
            "-DCMAKE_PROJECT_DKMaterial_INCLUDE={}",
            native_dir
                .join("glass_style.cmake")
                .display()
                .to_string()
                .replace('\\', "/")
        ))
        .status()
        .unwrap_or_else(|e| panic!("执行 CMake 配置 DKMaterial 失败 ({}): {e}", cmake.display()));
    assert!(cfg_status.success(), "CMake 配置 DKMaterial 失败");

    let build_status = Command::new(&cmake)
        .arg("--build")
        .arg(build_dir)
        .arg("--config")
        .arg("Release")
        .arg("--target")
        .arg("DKMaterial")
        .arg("--parallel")
        .status()
        .unwrap_or_else(|e| panic!("执行 CMake 编译 DKMaterial 失败: {e}"));
    assert!(build_status.success(), "CMake 编译 DKMaterial 静态库失败");
}

#[cfg(target_os = "windows")]
fn link_dkmaterial(lib_dir: &Path) {
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=static=DKMaterial");
    for sys_lib in [
        "user32",
        "gdi32",
        "dwmapi",
        "d2d1",
        "comctl32",
        "advapi32",
        "windowsapp",
        "CoreMessaging",
        "dxguid",
        "ole32",
        "oleaut32",
    ] {
        println!("cargo:rustc-link-lib={sys_lib}");
    }
}

#[cfg(target_os = "windows")]
fn emit_rerun_for_dir(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

#[cfg(target_os = "windows")]
fn find_cmake_exe() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("DKMATERIAL_CMAKE") {
        let p = PathBuf::from(custom);
        if p.is_file() && is_cmake_at_least_3_20(&p) {
            return Some(p);
        }
    }

    let path_cmake = PathBuf::from("cmake.exe");
    if is_cmake_at_least_3_20(&path_cmake) {
        return Some(path_cmake);
    }

    let vswhere =
        PathBuf::from(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
    if vswhere.is_file() {
        if let Ok(out) = Command::new(&vswhere)
            .args(["-latest", "-products", "*", "-property", "installationPath"])
            .output()
        {
            if out.status.success() {
                let install = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !install.is_empty() {
                    let candidate = PathBuf::from(install)
                        .join(r"Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe");
                    if candidate.is_file() && is_cmake_at_least_3_20(&candidate) {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    for vs_root in [
        r"C:\Program Files\Microsoft Visual Studio",
        r"C:\Program Files (x86)\Microsoft Visual Studio",
    ] {
        let Ok(years) = std::fs::read_dir(vs_root) else {
            continue;
        };
        for year in years.flatten() {
            let Ok(editions) = std::fs::read_dir(year.path()) else {
                continue;
            };
            for edition in editions.flatten() {
                let candidate = edition
                    .path()
                    .join(r"Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe");
                if candidate.is_file() && is_cmake_at_least_3_20(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }

    None
}

#[cfg(target_os = "windows")]
fn is_cmake_at_least_3_20(cmake: &Path) -> bool {
    let Ok(out) = Command::new(cmake).arg("--version").output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(first_line) = text.lines().next() else {
        return false;
    };
    let Some(ver_str) = first_line.split_whitespace().last() else {
        return false;
    };
    let mut parts = ver_str.split('.');
    let major: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor_raw = parts.next().unwrap_or("0");
    let minor: u32 = minor_raw
        .split('-')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (major, minor) >= (3, 20)
}
