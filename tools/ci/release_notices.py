"""Generate plain-text notices offline from the same locked build as the binaries."""

from collections import defaultdict
from functools import cache
import json
from pathlib import Path
import subprocess
from textwrap import dedent
import tomllib
from xml.etree import ElementTree


TARGETS = {
    "windows-x64": "x86_64-pc-windows-msvc",
    "macos-arm64": "aarch64-apple-darwin",
    "linux-x64": "x86_64-unknown-linux-gnu",
    "linux-arm64": "aarch64-unknown-linux-gnu",
}

# Additional terms for embedded data, native codecs and vendored code.
EXTRAS = {
    "bzip2-sys": ("bzip2-1.0.8/LICENSE",),
    "dpi": ("LICENSE-LIBM-MIT",),
    "encoding_rs": ("LICENSE-WHATWG",),
    "gilrs": ("SDL_GameControllerDB/LICENSE",),
    "liblzma-sys": ("xz/COPYING.0BSD",),
    "libz-sys": ("src/zlib/LICENSE",),
    "regex-syntax": ("src/unicode_tables/LICENSE-UNICODE",),
    "tracing-core": ("src/spin/LICENSE",),
    "unicode-ident": ("LICENSE-UNICODE",),
    "wayland-protocols": ("protocols/COPYING",),
    "zstd-sys": ("LICENSE.BSD-3-Clause", "zstd/LICENSE"),
}

# Cover the core protocol, the standard extension collection, and the WLR
# and KDE definitions referenced by smithay-client-toolkit and winit.
PROTOCOLS = {
    "wayland-client": "wayland.xml",
    "wayland-protocols": "protocols/**/*.xml",
    "wayland-protocols-wlr": "wlr-protocols/unstable/wlr-layer-shell-unstable-v1.xml",
    "wayland-protocols-plasma": "plasma-wayland-protocols/src/protocols/blur.xml",
}

# Files omitted from the published crates, kept under tools/ci/licenses.
# bcdec_rs-MIT: ScanMountGoat/image_dds@5e1ef829 LICENSE
# bcdec-MIT: iOrange/bcdec@80859ed3 LICENSE (MIT option)
# objc2-MIT: madsmtm/objc2@4fc083f1 LICENSE.txt
# structured-zstd-NOTICE: structured-world/structured-zstd@ce7747a9 NOTICE
# Cantarell-OFL: Cantarell-Regular.ttf name ID 0 in sctk-adwaita 0.10.1 and SIL OFL 1.1.
LOCAL_EXTRAS = {
    "bcdec_rs": ("bcdec-MIT.txt", "bcdec port [MIT]"),
    "structured-zstd": ("structured-zstd-NOTICE.txt", "NOTICE"),
    "sctk-adwaita": ("Cantarell-OFL.txt", "Cantarell Regular, window title font [OFL-1.1]"),
}


def read_bytes(path):
    if any(part.is_symlink() for part in (path, *path.parents)):
        raise ValueError(f"unexpected symbolic link in release input: {path}")
    data = path.read_bytes()
    if not data.strip():
        raise ValueError(f"empty release input: {path}")
    return data


def read(path):
    return read_bytes(path).decode("utf-8-sig").replace("\r\n", "\n").strip()


def protocol_notices(name, directory):
    definitions = defaultdict(list)
    for path in sorted(directory.glob(PROTOCOLS[name])):
        copyright = ElementTree.fromstring(read(path)).findtext("copyright")
        definitions[dedent(copyright).strip()].append(path.relative_to(directory).as_posix())
    if not definitions:
        raise FileNotFoundError(directory / PROTOCOLS[name])
    # Keep each definition's credits with its filename, sharing identical terms.
    for text, paths in definitions.items():
        credits, terms = text.split("\n\n", 1)
        if name == "wayland-protocols-plasma":
            terms += "\n\n" + read(directory / "plasma-wayland-protocols/COPYING.LIB")
        yield terms, ", ".join(paths) + "\n" + credits


def crash_notice(name, directory, platform):
    """Some platform-specific modules retain a separate attribution header."""
    if name == "crash-context" and platform == "linux-x64":
        path = "src/linux/getcontext/x86_64.rs"
        header, _ = read(directory / path).split("*/\n\n", 1)
        return path, header + "*/"
    if name == "crash-handler" and platform == "windows-x64":
        path = "src/windows/jmp.rs"
    elif name == "minidump-writer" and platform.startswith("linux-"):
        path = "src/linux/auxv/reader.rs"
    else:
        return None
    header, _ = read(directory / path).split("\n\n", 1)
    # The published rust-auxv attribution elides part of the MIT condition.
    header = header.replace("shall be in…substantial", "shall be included in all copies or substantial")
    return path, "\n".join(line.removeprefix("//").strip() for line in header.splitlines())


def cargo_packages(root, target):
    def cargo(*args):
        return subprocess.check_output(["cargo", *args, "--locked", "--offline"],
                                       cwd=root, encoding="utf-8")

    # metadata supplies real manifest paths, including patched Git dependencies.
    # tree selects the joint feature set without build, dev or proc-macro edges.
    metadata = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", target))
    packages = {}
    for package in metadata["packages"]:
        key = package["name"], "v" + package["version"]
        if key in packages:
            raise ValueError(f"ambiguous dependency: {key}")
        packages[key] = package
    tree = cargo("tree", "--target", target, "-p", "resonance", "-p", "resonance-import-cli",
                 "-p", "resonance-media-tools",
                 "--edges", "normal,no-proc-macro", "--prefix", "none", "--color", "never")
    keys = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    return [packages[key] for key in sorted(keys) if packages[key]["source"]]


def license_for(package, directory, local, apache):
    """Choose one offered license, retaining additional terms for AND expressions."""
    name = package["name"]
    declared = package["license"]
    # EXTRAS and the MikkTSpace notice below cover the second required license.
    code = {
        ("encoding_rs", "(Apache-2.0 OR MIT) AND BSD-3-Clause"): "MIT",
        ("unicode-ident", "(MIT OR Apache-2.0) AND Unicode-3.0"): "MIT",
        ("bevy_mikktspace", "Zlib AND (MIT OR Apache-2.0)"): "MIT",
        ("dpi", "Apache-2.0 AND MIT"): "Apache-2.0",
    }.get((name, declared), declared)
    choices = {term.strip() for term in (code or "").replace("/", " OR ").split(" OR ")}
    if "MIT" in choices:
        for filename in ("LICENSE-MIT", "LICENSE.MIT", "license-mit", "LICENSE-MIT.md", "LICENSES/MIT.txt"):
            if (directory / filename).is_file():
                return "MIT", directory / filename
    if "Apache-2.0" in choices:
        # Some workspace crates omit the common Apache text from their tarballs.
        for filename in ("LICENSE-APACHE", "LICENSE-APACHE.md", "LICENSE_A2", "LICENSE", "license"):
            if (directory / filename).is_file():
                return "Apache-2.0", directory / filename
        return "Apache-2.0", apache
    if code == "MIT":
        if name == "bcdec_rs":
            return code, local / "bcdec_rs-MIT.txt"
        # dispatch also declares MIT and names Steven Sheldon as its author.
        if name == "dispatch" or package.get("repository") == "https://github.com/madsmtm/objc2":
            return code, local / "objc2-MIT.txt"
    if code in ("BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "ISC", "MIT", "MIT-0", "MPL-2.0", "Zlib"):
        for filename in ("LICENSE", "LICENSE.txt", "LICENSE.md", "LICENSE-ZLIB.md"):
            if (directory / filename).is_file():
                return code, directory / filename
    raise ValueError(f"review license for {name} {package['version']}: {declared}")


def third_party_notices(root, platform):
    target = TARGETS[platform]
    packages = cargo_packages(root, target)
    directories = {p["name"]: Path(p["manifest_path"]).parent for p in packages}
    local = root / "tools/ci/licenses"
    checksums = {(p["name"], p["version"]): p["checksum"]
                 for p in tomllib.loads(read(root / "Cargo.lock"))["package"] if "checksum" in p}
    sources = []
    notices = defaultdict(list)
    for package in packages:
        name, version = package["name"], package["version"]
        directory = Path(package["manifest_path"]).parent
        license_id, path = license_for(package, directory, local, directories["bevy"] / "LICENSE-APACHE")
        label = f"{name} {version}"
        if package["source"].startswith("git+"):
            label += "  " + package["source"]
        notices[read(path)].append(f"{label}  [{license_id}]")
        for extra in EXTRAS.get(name, ()):
            notices[read(directory / extra)].append(f"{label}  {extra}")
        for extra in sorted(directory.iterdir()):
            if extra.name.upper().startswith(("COPYRIGHT", "NOTICE", "LICENSE-THIRD-PARTY")):
                notices[read(extra)].append(f"{label}  {extra.name}")
        if name in LOCAL_EXTRAS:
            filename, description = LOCAL_EXTRAS[name]
            notices[read(local / filename)].append(f"{label}  {description}")
        if name in PROTOCOLS:
            for terms, credits in protocol_notices(name, directory):
                notices[terms].append(f"{label}  {credits}")
        if crash := crash_notice(name, directory, platform):
            filename, text = crash
            notices[text].append(f"{label}  {filename}")
        if name == "bevy_mikktspace":
            # The original Zlib terms appear only in the crate's source header.
            _, header = read(directory / "src/lib.rs").split("//! # Copyright\n", 1)
            header, _ = header.split("//! # Advice", 1)
            notices[header.replace("//! ", "").replace("//!", "").strip()].append(f"{label}  [Zlib]")
        if name == "sctk-adwaita":
            label += " (rounded_headerbar_shape credits https://gitlab.com/snakedye/snui/ under MPL-2.0)"
        elif name == "minidump-writer" and platform == "macos-arm64":
            label += " (src/mac/process_reader.rs under MPL-2.0)"
        elif license_id != "MPL-2.0":
            continue
        sources.append(f"{label}\nhttps://static.crates.io/crates/{name}/{name}-{version}.crate\n"
                       f"SHA-256  {checksums[name, version]}")

    notices[read(root / "crates/presentation/src/anti_aliasing/LICENSE-SMAA")].append(
        "Bevy 0.19.1 SMAA shader and lookup tables")
    notices[read(directories["bevy_core_pipeline"] / "LICENSE-MIT")].append(
        "Bevy 0.20.1 fullscreen triangle shader [MIT]")
    notices[read(root / "resources/input-prompts/License.txt")].append("Kenney Input Prompts")
    notices[read(root / "crates/media/plmpeg/NOTICE.md")].append(
        "plmpeg 0.1.0 (the Native32Emu license is packaged as LICENSE-plmpeg)")

    sections = [
        f"Resonance third-party notices for {target}",
        "Mozilla Public License 2.0 source code\n\n"
        "Download the unmodified source for each covered component from the links below.\n"
        "Each .crate file is a gzip-compressed tar archive. Extract it with a tar utility.\n"
        "The SHA-256 checksums identify the exact releases used in this build.\n"
        "The full Mozilla Public License appears below.",
        *sources,
        "Licenses and acknowledgments\n\n"
        "These notices cover the game, importer and texture tool, including their embedded resources.\n"
        "The list includes normal dependencies for this target even if optimized out.\n"
        "Components with identical notices share a copy of the text.",
    ]
    if "wayland-protocols" in directories:
        sections.append("Wayland XML credits cover the full standard extension collection, including unused protocols.")
    for text, labels in notices.items():
        sections.append("=" * 72 + "\n" + "\n".join(labels) + "\n\n" + text)
    return "\n\n".join(sections) + "\n"


@cache
def license_files(root, platform):
    """Use the exact same bytes for the normal and symbols archives in this run."""
    mpeg = root / "crates/media/plmpeg"
    return {
        "LICENSE": read_bytes(root / "LICENSE"),
        "LICENSE-plmpeg": read_bytes(mpeg / "LICENSE"),
        "LICENSE-PL_MPEG": read_bytes(mpeg / "LICENSE-PL_MPEG"),
        "THIRD-PARTY-NOTICES.txt": third_party_notices(root, platform).encode("utf-8"),
    }
