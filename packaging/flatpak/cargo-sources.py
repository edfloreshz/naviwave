#!/usr/bin/env python3
import json
import sys
import tomllib

lock_path, output_path = sys.argv[1:]
with open(lock_path, "rb") as lock:
    packages = tomllib.load(lock)["package"]

sources = []
for package in packages:
    source = package.get("source")
    if source is None:
        continue
    name, version = package["name"], package["version"]
    if source != "registry+https://github.com/rust-lang/crates.io-index":
        sys.exit(f"{name} {version}: only crates.io dependencies are supported, not {source}")
    checksum = package["checksum"]
    destination = f"cargo/vendor/{name}-{version}"
    sources.append(
        {
            "type": "archive",
            "archive-type": "tar-gzip",
            "url": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
            "sha256": checksum,
            "dest": destination,
        }
    )
    sources.append(
        {
            "type": "inline",
            "contents": json.dumps({"package": checksum, "files": {}}),
            "dest": destination,
            "dest-filename": ".cargo-checksum.json",
        }
    )

sources.append(
    {
        "type": "inline",
        "contents": '[source.crates-io]\nreplace-with = "vendored-sources"\n\n'
        '[source.vendored-sources]\ndirectory = "/run/build/naviwave/cargo/vendor"\n',
        "dest": "cargo",
        "dest-filename": "config.toml",
    }
)

with open(output_path, "w") as output:
    json.dump(sources, output, indent=2)
