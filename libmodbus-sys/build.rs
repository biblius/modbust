use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Upstream libmodbus, tracked as a git submodule. Moving to another release is
/// a checkout of the new tag inside this directory.
const UPSTREAM_DIR: &str = "vendor/libmodbus";
const SOURCE_DIR: &str = "vendor/libmodbus/src";

/// Only the protocol core and the TCP backend are compiled; the RTU backend is
/// not built yet.
const SOURCES: &[&str] = &["modbus.c", "modbus-data.c", "modbus-tcp.c"];

type Version = (u32, u32, u32);

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=shim/errno.c");

    let target_os = env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS not set");
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    let include_dirs = build_vendored(&target_os, &target_env);

    let mut shim = cc::Build::new();
    shim.file("shim/errno.c");
    for dir in &include_dirs {
        shim.include(dir);
    }
    shim.compile("modbust_errno_shim");

    if target_os == "windows" {
        println!("cargo:rustc-link-lib=ws2_32");
    }
}

/// Reads the version out of the submodule's `configure.ac`, so the checked-out
/// tag is the single source of truth.
fn upstream_version() -> Version {
    let path = Path::new(UPSTREAM_DIR).join("configure.ac");
    let configure = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "cannot read {}: {error}\n\
             The libmodbus submodule is missing; run `git submodule update --init`.",
            path.display()
        )
    });
    let component = |name: &str| -> u32 {
        let marker = format!("m4_define([libmodbus_version_{name}], [");
        configure
            .lines()
            .find_map(|line| line.trim().strip_prefix(&marker))
            .and_then(|rest| rest.split(']').next())
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or_else(|| panic!("no libmodbus_version_{name} in {}", path.display()))
    };
    (component("major"), component("minor"), component("micro"))
}

fn build_vendored(target_os: &str, target_env: &str) -> Vec<PathBuf> {
    println!("cargo:rerun-if-changed={UPSTREAM_DIR}/configure.ac");
    println!("cargo:rerun-if-changed={SOURCE_DIR}");

    let version = upstream_version();
    println!(
        "cargo:rustc-env=LIBMODBUS_SYS_BUNDLED_VERSION={}.{}.{}",
        version.0, version.1, version.2
    );

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let generated = out_dir.join("include");
    fs::create_dir_all(&generated).expect("failed to create include dir");

    write_version_header(&generated, version);
    fs::write(
        generated.join("config.h"),
        config_header(target_os, version),
    )
    .expect("failed to write config.h");

    let vendor = PathBuf::from(SOURCE_DIR);
    let mut build = cc::Build::new();
    build.include(&generated).include(&vendor).warnings(false);

    // Like upstream's Makefile, force-include config.h: some sources test
    // HAVE_* macros before their own `#include <config.h>`.
    let config_h = generated.join("config.h");
    if build.get_compiler().is_like_msvc() {
        build.flag(format!("/FI{}", config_h.display()));
    } else {
        build.flag("-include").flag(config_h.display().to_string());
    }

    let patched_dir = out_dir.join("patched");
    fs::create_dir_all(&patched_dir).expect("failed to create patched source dir");
    let mut socket_checks = 0;
    for source in SOURCES {
        let (patched, checks) = lift_socket_limit(&vendor.join(source), &patched_dir);
        socket_checks += checks;
        build.file(patched);
    }
    assert!(
        socket_checks > 0,
        "libmodbus no longer compares sockets against FD_SETSIZE; \
         drop lift_socket_limit from build.rs"
    );

    if target_os == "windows" {
        build.define("MODBUST_SOCKET_LIMIT", "0x7fffffff");
        build.define("_CRT_SECURE_NO_WARNINGS", None);
        if target_env == "msvc" {
            // MODBUS_API expands to dllimport unless DLLBUILD is set, which would
            // break linking the static archive.
            build.define("DLLBUILD", None);
        }
    } else {
        build.define("MODBUST_SOCKET_LIMIT", "FD_SETSIZE");
    }

    build.compile("modbus");

    let include = out_dir.join("modbus-include");
    fs::create_dir_all(&include).expect("failed to create public include dir");
    for header in ["modbus.h", "modbus-tcp.h", "modbus-rtu.h"] {
        fs::copy(vendor.join(header), include.join(header)).expect("failed to copy header");
    }
    fs::copy(
        generated.join("modbus-version.h"),
        include.join("modbus-version.h"),
    )
    .expect("failed to copy version header");
    println!("cargo:include={}", include.display());

    vec![generated, vendor]
}

/// libmodbus drops every socket whose value is `FD_SETSIZE` or more. On Unix
/// that keeps descriptors inside the `fd_set` bitmap, but a Windows socket is a
/// handle with an arbitrary value (usually far above the default of 64) and its
/// `fd_set` is a list of handles, so there the check rejects every socket and no
/// connection is ever made. Writes a copy of `source` into `dir` that compares
/// against `MODBUST_SOCKET_LIMIT` instead, returning it and the number of checks
/// replaced.
fn lift_socket_limit(source: &Path, dir: &Path) -> (PathBuf, usize) {
    const CHECK: &str = ">= FD_SETSIZE";
    let text = fs::read_to_string(source)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", source.display()));
    let checks = text.matches(CHECK).count();
    let patched = dir.join(source.file_name().expect("source has a file name"));
    fs::write(&patched, text.replace(CHECK, ">= MODBUST_SOCKET_LIMIT"))
        .unwrap_or_else(|error| panic!("cannot write {}: {error}", patched.display()));
    (patched, checks)
}

fn write_version_header(dir: &Path, (major, minor, micro): Version) {
    let template = fs::read_to_string(Path::new(SOURCE_DIR).join("modbus-version.h.in"))
        .expect("failed to read modbus-version.h.in");
    let header = template
        .replace("@LIBMODBUS_VERSION_MAJOR@", &major.to_string())
        .replace("@LIBMODBUS_VERSION_MINOR@", &minor.to_string())
        .replace("@LIBMODBUS_VERSION_MICRO@", &micro.to_string())
        .replace("@LIBMODBUS_VERSION@", &format!("{major}.{minor}.{micro}"));
    fs::write(dir.join("modbus-version.h"), header).expect("failed to write modbus-version.h");
}

/// Replacement for the autotools-generated `config.h`. Only the macros that the
/// core and TCP sources actually test are defined.
fn config_header(target_os: &str, (major, minor, micro): Version) -> String {
    let mut defines: Vec<String> = vec![
        "HAVE_ERRNO_H".into(),
        "HAVE_FCNTL_H".into(),
        "HAVE_LIMITS_H".into(),
        "HAVE_SYS_TYPES_H".into(),
        "HAVE_TIME_H".into(),
        "HAVE_STRERROR".into(),
    ];

    if target_os == "windows" {
        defines.push("HAVE_WINSOCK2_H".into());
    } else {
        defines.extend(
            [
                "HAVE_ARPA_INET_H",
                "HAVE_NETDB_H",
                "HAVE_NETINET_IN_H",
                "HAVE_NETINET_IP_H",
                "HAVE_NETINET_TCP_H",
                "HAVE_SYS_SOCKET_H",
                "HAVE_SYS_TIME_H",
                "HAVE_UNISTD_H",
                "HAVE_GAI_STRERROR",
                "HAVE_GETADDRINFO",
                "HAVE_GETTIMEOFDAY",
                "HAVE_INET_NTOP",
                "HAVE_INET_PTON",
                "HAVE_SELECT",
                "HAVE_SOCKET",
            ]
            .map(String::from),
        );
    }

    if target_os == "linux" || target_os == "android" {
        defines.push("HAVE_ACCEPT4".into());
    }

    // These platforms declare strlcpy in <string.h>; libmodbus' fallback
    // definition would clash with the system prototype (or fortify macro).
    if matches!(
        target_os,
        "macos" | "ios" | "freebsd" | "openbsd" | "netbsd" | "dragonfly"
    ) {
        defines.push("HAVE_STRLCPY".into());
    }

    let mut header = String::from("#ifndef MODBUST_CONFIG_H\n#define MODBUST_CONFIG_H\n");
    if target_os != "windows" {
        // Equivalent of autoconf's AC_USE_SYSTEM_EXTENSIONS (accept4, IPTOS_*, ...).
        for extension in [
            "_GNU_SOURCE",
            "_DARWIN_C_SOURCE",
            "_ALL_SOURCE",
            "_NETBSD_SOURCE",
            "_OPENBSD_SOURCE",
            "_POSIX_PTHREAD_SEMANTICS",
            "__EXTENSIONS__",
        ] {
            header.push_str(&format!(
                "#ifndef {extension}\n#define {extension} 1\n#endif\n"
            ));
        }
    }
    for define in defines {
        header.push_str(&format!("#define {define} 1\n"));
    }
    header.push_str(&format!(
        "#define PACKAGE \"libmodbus\"\n#define VERSION \"{major}.{minor}.{micro}\"\n"
    ));
    header.push_str("#endif\n");
    header
}
