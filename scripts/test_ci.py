import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml


ROOT = Path(__file__).resolve().parents[1]


class WorkflowTests(unittest.TestCase):
    def test_read_only_pull_request(self):
        source = (ROOT / ".github/workflows/ci.yml").read_text()
        workflow = yaml.load(source, Loader=yaml.BaseLoader)
        self.assertEqual(workflow["on"], "pull_request")
        self.assertEqual(workflow["permissions"], {"contents": "read"})
        self.assertNotIn("secrets", source)
        self.assertEqual(list(workflow["jobs"]), ["desktop"])
        job = workflow["jobs"]["desktop"]
        self.assertEqual(job["runs-on"], "ubuntu-24.04")
        self.assertNotIn("permissions", job)
        self.assertNotIn("continue-on-error", job)
        steps = job["steps"]
        for step in steps:
            self.assertNotIn("continue-on-error", step)
        self.assertEqual(steps[0]["uses"].split("@")[0], "actions/checkout")
        self.assertEqual(steps[0]["with"]["persist-credentials"], "false")
        self.assertEqual(steps[1]["with"]["node-version"], "24")
        self.assertEqual(steps[-1]["run"], "bash scripts/ci.sh")

    def test_locked_workspace_checks(self):
        scripts = json.loads((ROOT / "package.json").read_text())["scripts"]
        self.assertIn("cargo fmt --all -- --check", scripts["format:check"])
        self.assertIn("tsc --noEmit", scripts["lint"])
        self.assertIn("cargo clippy --locked --workspace --all-targets", scripts["lint"])
        self.assertIn("vitest run && cargo test --locked --workspace", scripts["test"])


class CheckTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        for lock in ["Cargo.lock", "package-lock.json"]:
            (self.root / lock).touch()
        for tool in ["npm", "cargo"]:
            path = self.root / tool
            path.write_text("""#!/bin/bash
set -eu
for dir in "$HOME" "$TMPDIR" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_STATE_HOME" "$XDG_RUNTIME_DIR"; do
  [[ "$dir" == "$PWD"/* && -d "$dir" ]] || exit 2
done
echo "${0##*/} $*" >> calls
if [[ "$1" == run && "${2:-}" == --locked ]]; then
  echo "simulation=$simulation actual_evidence=none G01=pending tool=fake target=synthetic"
  echo "scenario=Match"
  echo "experiment=Ok(true) restored=Ok(true)"
  exit "$result"
fi
""")
            path.chmod(0o700)

    def check(self, simulation="true", result="0"):
        env = dict(os.environ, PATH=f"{self.root}:/usr/bin:/bin", TMPDIR=str(self.root),
                   simulation=simulation, result=result)
        return subprocess.run(["bash", ROOT / "scripts/ci.sh"], cwd=self.root,
                              env=env, capture_output=True, text=True)

    def test_success(self):
        process = self.check()
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual((self.root / "calls").read_text().splitlines(), [
            "npm ci --ignore-scripts",
            "cargo metadata --locked --format-version 1",
            "npm run format:check",
            "npm run lint",
            "npm test",
            "cargo run --locked -p cm-adapters --example practice -- --simulate match",
            "npm run build",
            "cargo build --locked --workspace --features content-manager-linux/custom-protocol",
        ])

    def test_unverified_fixture(self):
        (self.root / "fixtures").mkdir()
        process = self.check()
        self.assertEqual(process.returncode, 1)
        self.assertIn("Unverified fixtures", process.stderr)
        self.assertFalse((self.root / "calls").exists())

    def test_invalid_provenance(self):
        self.assertEqual(self.check(simulation="false").returncode, 1)
        self.assertNotIn("npm run build", (self.root / "calls").read_text())

    def test_simulation_failure_survives_tee(self):
        self.assertEqual(self.check(result="17").returncode, 17)


if __name__ == "__main__":
    unittest.main()
