//! For Windows: compiles the shaders with the compiler that ships with it, so the app never has to load it, and draws the icon.
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

use std::{env, ffi::c_void, fs, path::Path, ptr::null_mut, slice};

unsafe extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(library: *mut c_void, name: *const u8) -> *mut c_void;
}

type Compile = unsafe extern "system" fn(
    *const u8, usize, *const u8, *const c_void, *const c_void, *const u8, *const u8, u32, u32, *mut *mut Blob, *mut *mut Blob,
) -> i32;

#[repr(C)]
struct Blob {
    calls: *const BlobCalls,
}

#[repr(C)]
struct BlobCalls {
    unknown: [usize; 3],
    data: unsafe extern "system" fn(*mut Blob) -> *const u8,
    len: unsafe extern "system" fn(*mut Blob) -> usize,
}

unsafe fn bytes<'a>(blob: *mut Blob) -> &'a [u8] {
    unsafe {
        let calls = &*(*blob).calls;
        slice::from_raw_parts((calls.data)(blob), (calls.len)(blob))
    }
}

fn main() {
    println!("cargo:rerun-if-changed=src/shaders.hlsl");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let out = env::var("OUT_DIR").unwrap();
    shaders(Path::new(&out));
    let icon = Path::new(&out).join("icon.o");
    fs::write(&icon, resources()).unwrap();
    println!("cargo:rustc-link-arg-bins={}", icon.display());
}

/// Other systems cannot compile them. Empty ones are enough to check the Windows code there, but not to run it.
#[cfg(not(windows))]
fn shaders(out: &Path) {
    assert_ne!(env::var("PROFILE").unwrap(), "release", "the finished Windows app can only be built on Windows");
    for name in ["flake_vs", "flake_ps", "pile_vs", "pile_ps"] {
        fs::write(out.join(name), []).unwrap();
    }
}

#[cfg(windows)]
fn shaders(out: &Path) {
    let source = fs::read("src/shaders.hlsl").unwrap();
    unsafe {
        let library = LoadLibraryA(c"d3dcompiler_47.dll".as_ptr().cast());
        let compile = GetProcAddress(library, c"D3DCompile".as_ptr().cast());
        assert!(!compile.is_null(), "d3dcompiler_47.dll is missing from this Windows");
        let compile: Compile = std::mem::transmute(compile);
        for (entry, target) in [(c"flake_vs", c"vs_4_0"), (c"flake_ps", c"ps_4_0"), (c"pile_vs", c"vs_4_0"), (c"pile_ps", c"ps_4_0")] {
            let (mut code, mut errors) = (null_mut(), null_mut());
            const OPTIMIZE: u32 = 1 << 15;
            let r = compile(
                source.as_ptr(), source.len(), c"shaders.hlsl".as_ptr().cast(), null_mut(), null_mut(),
                entry.as_ptr().cast(), target.as_ptr().cast(), OPTIMIZE, 0, &mut code, &mut errors,
            );
            if r < 0 {
                panic!("{}", if errors.is_null() { "shader compiler failed".into() } else { String::from_utf8_lossy(bytes(errors)) });
            }
            fs::write(out.join(entry.to_str().unwrap()), bytes(code)).unwrap();
        }
    }
}

/// A window with a cap of snow.
const ICON: [&[u8; 16]; 16] = [
    b"................",
    b"...W......b.....",
    b".......W.....W..",
    b"....WWWW..WWW...",
    b"..WWWWWWWWWWWWW.",
    b".WWWWWWWWWWWWWW.",
    b".iWWiWWWWWiWWWi.",
    b".biibiiWiibiibb.",
    b".bbbbbbbbbbbbbb.",
    b".bnnnnnWnnnnnnb.",
    b".bnWnnnnnnnnWnb.",
    b".bnnnnnnnnnnnnb.",
    b".bnnnnWnnnnnnnb.",
    b".bnnnnnnnnWnnnb.",
    b".bbbbbbbbbbbbbb.",
    b"................",
];
const COLORS: [(u8, u32); 5] = [(b'.', 0), (b'W', 0xFFFFFF), (b'i', 0xD6E6FB), (b'b', 0x8DB6EE), (b'n', 0x1D2858)];

fn put(to: &mut Vec<u8>, words: &[u32]) {
    words.iter().for_each(|w| to.extend(w.to_le_bytes()));
}

/// One size of the icon in the format Windows wants: 16 colors, bottom row first, then a mask of what is see-through.
fn image(size: usize) -> Vec<u8> {
    let mut v = vec![];
    put(&mut v, &[40, size as u32, size as u32 * 2, 4 << 16 | 1, 0, 0, 0, 0, 0, 0]);
    put(&mut v, &std::array::from_fn::<u32, 16, _>(|i| COLORS.get(i).map_or(0, |c| c.1)));
    let at = |x: usize, y: usize| COLORS.iter().position(|c| c.0 == ICON[(size - 1 - y) * 16 / size][x * 16 / size]).unwrap() as u8;
    let mut rows = |bits: usize, value: &dyn Fn(usize, usize) -> u8| {
        for y in 0..size {
            let mut row = vec![0u8; (size * bits).div_ceil(32) * 4];
            for x in 0..size {
                row[x * bits / 8] |= value(x, y) << (8 - bits - x * bits % 8);
            }
            v.extend(row);
        }
    };
    rows(4, &at);
    rows(1, &|x, y| (at(x, y) == 0) as u8);
    v
}

/// The object file a resource compiler would have made; the GNU toolchain comes without one.
fn resources() -> Vec<u8> {
    const SIZES: [usize; 4] = [16, 32, 48, 256];
    let mut files: Vec<Vec<u8>> = SIZES.map(image).into();
    let mut group = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    for (i, size) in SIZES.into_iter().enumerate() {
        // 256 is written as 0.
        group.extend([size as u8, size as u8, 16, 0, 1, 0, 4, 0]);
        put(&mut group, &[files[i].len() as u32]);
        group.extend([i as u8 + 1, 0]);
    }
    files.push(group);

    // Three levels of folders: kind (3 is an icon image, 14 a group of them), number, language.
    const FOLDER: u32 = 1 << 31;
    let n = files.len() as u32;
    let folder = |v: &mut Vec<u8>, entries: &[(u32, u32)]| {
        put(v, &[0, 0, 0, (entries.len() as u32) << 16]);
        entries.iter().for_each(|e| put(v, &[e.0, e.1]));
    };
    let images = 32;
    let groups = images + 16 + 8 * (n - 1);
    let languages = groups + 24;
    let leaves = languages + 24 * n;
    let mut v = vec![];
    folder(&mut v, &[(3, FOLDER | images), (14, FOLDER | groups)]);
    folder(&mut v, &(0..n - 1).map(|i| (i + 1, FOLDER | (languages + 24 * i))).collect::<Vec<_>>());
    folder(&mut v, &[(1, FOLDER | (languages + 24 * (n - 1)))]);
    (0..n).for_each(|i| folder(&mut v, &[(1033, leaves + 16 * i)]));
    let mut at = leaves + 16 * n;
    for f in &files {
        put(&mut v, &[at, f.len() as u32, 0, 0]);
        at += f.len().next_multiple_of(8) as u32;
    }
    for f in &files {
        v.extend(f);
        v.resize(v.len().next_multiple_of(8), 0);
    }

    // Wrapped as an object file with one section. The linker has to turn the position of each file into an address.
    let start = 20 + 40;
    let len = v.len() as u32;
    let mut o = vec![0x64, 0x86, 1, 0];
    put(&mut o, &[0, start + len + 10 * n, 1, 0]);
    o.extend(b".rsrc\0\0\0");
    put(&mut o, &[0, 0, len, start, start + len, 0, n, 0x4000_0040]);
    o.extend(v);
    for i in 0..n {
        put(&mut o, &[leaves + 16 * i, 0]);
        o.extend([3, 0]);
    }
    o.extend(b".rsrc\0\0\0");
    put(&mut o, &[0]);
    o.extend([1, 0, 0, 0, 3, 0]);
    put(&mut o, &[4]);
    o
}
