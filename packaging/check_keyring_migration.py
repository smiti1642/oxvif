"""Opt-in native keyring migration probe, isolated from the workspace dependency graph.

Checks that keyring 3.6.3, which the CLI used up to 0.19.0, and the credential store of
the CLI in this checkout read, update and delete each other's entries.
Writes and removes one unique synthetic account under the production service name.
Requires a disposable/unlocked native credential session. Does not inspect user entries.
Passing one platform does not validate locked/denied/reconnection behavior or another OS.
"""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

# The features the CLI selected in keyring 3.6.3, by platform.
KEYRING3_FEATURES = {"win32": ['windows-native'], "darwin": ['apple-native'],
                     "linux": ['sync-secret-service', 'crypto-rust', 'vendored']}


def manifest(platform, repository):
    """The manifest of the probe: keyring 3.6.3 beside the CLI of this checkout."""
    return '\n'.join([
        '[package]', 'name = "oxvif-keyring-migration-probe"', 'version = "0.0.0"',
        'edition = "2024"', 'rust-version = "1.88"', '[workspace]', '[dependencies]',
        'keyring3 = { package = "keyring", version = "=3.6.3", default-features = false, features = '
        + json.dumps(KEYRING3_FEATURES[platform]) + ' }',
        'oxvif-cli = { path = ' + json.dumps((repository / 'crates/oxvif-cli').as_posix()) + ' }', '',
    ])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run-native", action="store_true", required=True,
                        help="run against this host's native credential backend")
    parser.parse_args()
    if sys.platform not in KEYRING3_FEATURES:
        parser.error("unsupported native platform")
    repository = Path(__file__).resolve().parent.parent
    # keyring 3.6.3 and its lockfile entries stay out of the production workspace.
    with tempfile.TemporaryDirectory(prefix="oxvif-keyring-migration-") as temporary:
        root = Path(temporary)
        (root / 'src').mkdir()
        (root / 'src/main.rs').write_bytes(Path(__file__).with_name('keyring_migration_probe.rs').read_bytes())
        (root / 'Cargo.toml').write_bytes(manifest(sys.platform, repository).encode())
        # Start from the production lockfile, so the CLI is built from the versions it ships with.
        shutil.copyfile(repository / 'Cargo.lock', root / 'Cargo.lock')
        return subprocess.call(['cargo', 'run', '--manifest-path', str(root / 'Cargo.toml')])


if __name__ == '__main__':
    raise SystemExit(main())
