#!/usr/bin/env python3
"""Compare path rules and Pion against nextest on pinned public workspaces."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import xml.etree.ElementTree as ET

CORPUS = Path(__file__).resolve().parents[1] / "benchmarks/public/corpus.json"


def main():
    corpus = json.loads(CORPUS.read_text())
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", choices=corpus, help="pinned workspace from the public corpus")
    parser.add_argument("repo", type=Path, help="disposable, clean checkout of the workspace")
    parser.add_argument("pion", type=Path, help="path to the cargo-pion executable")
    parser.add_argument("output", type=Path, help="output directory outside the workspace checkout")
    parser.add_argument("mode", choices=["history", "regressions", "timings"])
    parser.add_argument(
        "--resume", action="store_true", help="skip finished historical or regression replays"
    )
    parser.add_argument("--case", action="append", help="limit regression replay to these commit prefixes")
    args = parser.parse_args()
    profile = corpus[args.project]
    if args.resume and args.mode == "timings":
        parser.error("timing runs require a new output directory for cold builds")
    if args.case and (args.mode != "regressions" or set(args.case) - profile["regressions"].keys()):
        parser.error("--case requires regression revisions listed in the project profile")
    repo = args.repo.resolve()
    output = args.output.resolve()
    if output.is_relative_to(repo):
        parser.error("write benchmark outputs outside the workspace checkout")
    bench = Benchmark(repo, args.pion.resolve(), output, profile)
    if bench.git("status", "--porcelain"):
        parser.error("a clean checkout is required")
    branch = bench.git("branch", "--show-current").strip()
    original = bench.git("rev-parse", "HEAD").strip()
    bench.output.mkdir(parents=True, exist_ok=args.resume)
    lockfile = repo / "Cargo.lock"
    if "lock_seed" in profile and not lockfile.exists():
        shutil.copyfile(CORPUS.parent / profile["lock_seed"], lockfile)
    bench.configure_runner()
    bench.resume = args.resume
    try:
        anchor = profile["anchor"]
        bench.git("switch", "--detach", anchor)
        bench.rules = bench.freeze_path_rules()
        bench.save(bench.output / "path-rules.json", bench.rules)
        if args.mode == "history":
            revisions = bench.git(
                "log", f"-{profile['history_count']}", "--first-parent", "--format=%H",
                anchor, "--", "*.rs",
            ).splitlines()
            if len(revisions) != profile["history_count"]:
                raise ValueError("fetch more of the workspace's history")
            for revision in revisions:
                bench.replay(revision)
        elif args.mode == "regressions":
            for revision in args.case or profile["regressions"]:
                bench.replay(revision, regression=profile["regressions"][revision])
        else:
            bench.time_runs()
    finally:
        if branch:
            bench.git("switch", branch)
        else:
            bench.git("switch", "--detach", original)


class Benchmark:
    def __init__(self, repo, pion, output, profile):
        self.repo = repo
        self.pion = [str(pion), "pion"]
        self.output = output
        self.profile = profile
        self.locked = ["--locked"] if profile["locked"] else []
        self.env = {
            **os.environ, "RUSTUP_TOOLCHAIN": "1.99.1", "RUSTC_WRAPPER": "",
            "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_TEST_DEBUG": "0",
            "CARGO_INCREMENTAL": "1", "CARGO_BUILD_JOBS": "8",
        }
        self.env.pop("RUSTC_WORKSPACE_WRAPPER", None)
        self.env["CARGO_TARGET_DIR"] = str(output / "target")
        self.features = []
        self.nextest = [
            "cargo", "nextest", "run", *self.locked, "--no-fail-fast",
            "--no-tests", "pass", "--user-config-file", "none", "--test-threads", "8",
            "--status-level", "fail", "--final-status-level", "fail",
        ]

    def configure_runner(self):
        # Ripgrep's ignore tests otherwise share temporary paths across nextest processes.
        if not self.profile.get("isolate_test_tmp", False):
            return
        runner = self.output / "run-test.sh"
        runner.write_text(
            'export TMPDIR="$PION_BENCH_TEST_TMP/${NEXTEST_TEST_GLOBAL_SLOT:-0}"\n'
            'exec "$@"\n'
        )
        slots = self.output / "tmp"
        for slot in range(16):
            (slots / str(slot)).mkdir(parents=True, exist_ok=True)
        self.env["PION_BENCH_TEST_TMP"] = str(slots)
        self.nextest.extend([
            "--config", 'target."cfg(all())".runner=' + json.dumps(["/bin/sh", str(runner)]),
        ])

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, text=True)

    def run(self, args, log, *, stdout=None, accepted=(0,)):
        started = time.perf_counter()
        with log.open("w") as stream:
            if stdout is None:
                process = subprocess.run(args, cwd=self.repo, env=self.env, stdout=stream, stderr=stream)
            else:
                with stdout.open("w") as result:
                    process = subprocess.run(args, cwd=self.repo, env=self.env, stdout=result, stderr=stream)
        seconds = time.perf_counter() - started
        if process.returncode not in accepted:
            raise RuntimeError(f"{args} returned {process.returncode}; see {log}")
        return seconds, process.returncode

    @staticmethod
    def save(path, data):
        path.write_text(json.dumps(data, indent=2) + "\n")

    def workspace_packages(self):
        metadata = subprocess.check_output(
            ["cargo", "metadata", *self.locked, "--no-deps", "--format-version=1"],
            cwd=self.repo, env=self.env, text=True,
        )
        return {package["name"]: package for package in json.loads(metadata)["packages"]}

    def freeze_path_rules(self):
        members = self.workspace_packages()
        direct = {name: set() for name in members}
        dev = {name: set() for name in members}
        for name, package in members.items():
            for dependency in package["dependencies"]:
                if dependency["name"] in members and not dependency["optional"]:
                    edges = dev if dependency["kind"] == "dev" else direct
                    edges[name].add(dependency["name"])

        def follows(dependencies):
            reached = set()
            while dependencies:
                dependency = dependencies.pop()
                if dependency not in reached:
                    reached.add(dependency)
                    dependencies.extend(direct[dependency] - reached)
            return reached

        affected = {name: {name} for name in members}
        for owner in members:
            for dependency in follows(list(direct[owner] | dev[owner])):
                affected[dependency].add(owner)
        prefixes = {
            str(Path(package["manifest_path"]).parent.relative_to(self.repo)) + "/": name
            for name, package in members.items()
            if Path(package["manifest_path"]).parent != self.repo
        }
        prefixes.update(self.profile["root_paths"])
        return {
            "prefixes": prefixes,
            "downstream": {name: sorted(owners) for name, owners in affected.items()},
        }

    def path_packages(self, changed):
        owners = set()
        all_packages = set(self.rules["downstream"])
        for path in changed:
            matches = [name for prefix, name in self.rules["prefixes"].items() if path.startswith(prefix)]
            if matches:
                owners.update(matches)
            elif path.endswith((".md", ".adoc")) or path in {"COPYING", "UNLICENSE", "LICENSE-MIT"}:
                continue
            else:
                return all_packages, all_packages
        downstream = {consumer for owner in owners for consumer in self.rules["downstream"][owner]}
        return owners, downstream

    def prepare(self, directory, base, *, head=None):
        listed = directory / "changed-paths.txt"
        start = time.perf_counter()
        changed = self.git("diff", "--name-only", "--no-renames", base, "--").splitlines()
        owners, downstream = self.path_packages(changed)
        path_seconds = time.perf_counter() - start
        listed.write_text("\n".join(changed) + "\n")
        index = directory / "index.scip"
        index_seconds = self.build_index(index)
        common = self.pion + ["plan", "--base", base, "--format", "json"]
        if head:
            common.extend(["--head", head])
        graph = directory / "cargo_graph.json"
        scip = directory / "scip.json"
        graph_seconds, _ = self.run(common, directory / "cargo_graph.log", stdout=graph)
        scip_seconds, _ = self.run(common + ["--scip", str(index)], directory / "scip.log", stdout=scip)
        plans = {"cargo_graph": graph, "scip": scip}
        durations = {
            "index": index_seconds, "path": path_seconds,
            "cargo_graph_plan": graph_seconds, "scip_plan": scip_seconds,
        }
        return owners, downstream, plans, durations

    def build_index(self, index):
        if self.features:
            config = index.parent / "rust-analyzer.json"
            self.save(config, {"cargo": {"features": self.features}})
            command = [
                "rust-analyzer", "scip", str(self.repo), "--output", str(index),
                "--config-path", str(config),
            ]
        else:
            command = self.pion + ["index", "--output", str(index)]
        seconds, _ = self.run(command, index.with_suffix(".build.log"))
        return seconds

    def base_index_plan(self, directory, base, head):
        index = directory / "base.scip"
        self.git("switch", "--detach", base)
        try:
            index_seconds = self.build_index(index)
        finally:
            self.git("switch", "--detach", head)
        plan = directory / "scip_base.json"
        plan_seconds, _ = self.run(
            self.pion + [
                "plan", "--base", base, "--head", head, "--scip", str(index),
                "--scip-revision", "base", "--format", "json",
            ],
            directory / "scip-base-plan.log", stdout=plan,
        )
        return plan, {
            "base_index": index_seconds, "scip_base_plan": plan_seconds,
            "base_index_size_bytes": index.stat().st_size,
        }

    def test(self, directory, label, packages=None, filterset=None, *, target=None):
        if packages == set():
            return {}, 0.0
        config = directory / f"{label}.toml"
        junit = directory / f"{label}.xml"
        self.save_config(config, junit)
        junit.unlink(missing_ok=True)
        command = self.nextest + ["--config-file", str(config), "--profile", "bench"]
        if target is not None:
            command.extend(["--target-dir", str(target)])
        features = [
            feature for feature in self.features
            if packages is None or feature.split("/", 1)[0] in packages
        ]
        if features:
            command.extend(["--features", ",".join(features)])
        if packages is None:
            command.append("--workspace")
        else:
            members = self.workspace_packages()
            for package in sorted(packages):
                command.extend(["-p", members[package]["id"]])
        if filterset:
            command.extend(["-E", filterset])
        seconds, status = self.run(command, directory / f"{label}.log", accepted=(0, 4, 100))
        if not junit.exists() and status in (0, 4) and filterset:
            return {}, seconds
        cases = {}
        for case in ET.parse(junit).iter("testcase"):
            if case.find("skipped") is not None:
                continue
            key = (case.attrib["classname"], case.attrib["name"])
            if key in cases:
                raise ValueError(f"duplicate testcase: {key}")
            cases[key] = case.find("failure") is not None or case.find("error") is not None
        if (status == 100) != any(cases.values()):
            raise ValueError(f"nextest and JUnit disagree for {label}")
        return cases, seconds

    @staticmethod
    def save_config(config, junit):
        config.write_text("[profile.bench.junit]\npath = " + json.dumps(str(junit)) + "\n")

    def inventory(self, directory, label, filterset=None):
        output = directory / f"{label}-inventory.json"
        command = [
            "cargo", "nextest", "list", *self.locked, "--workspace",
            "--message-format", "json", "--user-config-file", "none",
        ]
        if filterset:
            command.extend(["-E", filterset])
        self.run(command, directory / f"{label}-inventory.log", stdout=output)
        suites = json.loads(output.read_text())["rust-suites"]
        return {
            (binary_id, name): False
            for binary_id, suite in suites.items()
            for name, case in suite.get("testcases", {}).items()
            if case["kind"] == "test" and not case["ignored"]
            and case["filter-match"]["status"] == "matches"
        }

    def listed_selection(self, directory, label, full, packages, expression):
        if expression:
            listed = self.inventory(directory, label, expression)
            return {key: full[key] for key in listed}
        return {
            key: failed for key, failed in full.items()
            if key[0].split("::", 1)[0] in packages
        }

    def audit(self, directory, label, plan, junit):
        report = directory / f"{label}-audit.json"
        self.run(
            self.pion + ["audit", "--plan", str(plan), "--junit", str(junit), "--format", "json"],
            directory / f"{label}-audit.log", stdout=report, accepted=(0, 1),
        )
        return json.loads(report.read_text())

    def selection(self, directory, owners, downstream, plans):
        selection = {"full": (None, None), "owner_only": (owners, None), "path_rules": (downstream, None)}
        for mode, plan in plans.items():
            packages = set(json.loads(plan.read_text())["crates"])
            filter_file = directory / f"{mode}-filter.txt"
            self.run(
                self.pion + ["render", "--plan", str(plan), "--format", "nextest"],
                directory / f"{mode}-render.log", stdout=filter_file,
            )
            selection[mode] = (packages, filter_file.read_text().strip())
        return selection

    def restore_production(self, parent, paths, *, retain_inline_tests):
        for name in paths:
            if not retain_inline_tests:
                self.git("restore", f"--source={parent}", "--", name)
                continue
            path = self.repo / name
            marker = "\n#[cfg(test)]\nmod tests {"
            production, separator, _ = self.git("show", f"{parent}:{name}").partition(marker)
            _, fixed_separator, tests = path.read_text().partition(marker)
            if not separator or not fixed_separator:
                raise ValueError(f"missing inline test module: {name}")
            path.write_text(production + marker + tests)

    def replay(self, revision, *, regression=None):
        restore = () if regression is None else regression["paths"]
        self.git("switch", "--detach", revision)
        head = self.git("rev-parse", "HEAD").strip()
        parent = self.git("rev-parse", "HEAD^1").strip()
        directory = self.output / head[:7]
        if self.resume and (directory / "summary.json").exists():
            return
        directory.mkdir(exist_ok=self.resume)
        self.features = [] if regression is None else regression.get("features", [])
        print(f"Replaying {head[:7]} ({'regression' if restore else 'historical'})", flush=True)
        if restore:
            clean, _ = self.test(directory, "fixed-positive-control")
            if not clean or any(clean.values()):
                raise ValueError(f"regression positive control failed: {head}")
        try:
            if restore:
                self.restore_production(
                    parent, restore, retain_inline_tests=regression.get("keep_inline_tests", False),
                )
            base = head if restore else parent
            owners, downstream, plans, durations = self.prepare(directory, base, head=None if restore else head)
            full_run = bool(restore) or self.profile["history_runs_full_suite"]
            if full_run:
                full, full_seconds = self.test(directory, "full")
            else:
                full, full_seconds = self.inventory(directory, "full"), None
            if not full:
                raise ValueError(f"full run did not produce a test inventory: {head}")
            selection = self.selection(directory, owners, downstream, plans)
            methods = {}
            for label, (packages, expression) in selection.items():
                if label == "full":
                    cases, seconds = full, full_seconds
                elif restore:
                    cases, seconds = self.test(directory, label, packages, expression)
                else:
                    cases = self.listed_selection(directory, label, full, packages, expression)
                    seconds = None
                if set(cases) - set(full):
                    raise ValueError(f"selected run produced tests absent from full: {label}")
                if full_run and label in plans:
                    audit = self.audit(directory, label, plans[label], directory / "full.xml")
                    if audit["observed"] != len(full) or audit["failed"] != sum(full.values()):
                        raise ValueError(f"audit did not read all full outcomes: {label}")
                    if audit["selected"] != len(cases):
                        (directory / f"{label}-count-mismatch.txt").write_text(
                            f"Plan audit selected {audit['selected']}, actual nextest ran {len(cases)} tests.\n"
                        )
                methods[label] = {
                    "selected": len(cases),
                    "missed_failures": [list(key) for key, failed in full.items() if failed and not cases.get(key, False)],
                    "seconds": seconds,
                }
            report = {
                "head": head, "base": base,
                "title": self.git("log", "-1", "--format=%s").strip(),
                "reverted_paths": list(restore),
                "features": self.features,
                "changed_paths": (directory / "changed-paths.txt").read_text().splitlines(),
                "observed_by": "junit" if full_run else "nextest-list",
                "failures": sum(full.values()) if full_run else None,
                "seconds": durations, "methods": methods,
            }
            self.save(directory / "summary.json", report)
            print(head[:7], {key: item["selected"] for key, item in methods.items()}, flush=True)
            if full_run:
                print(f"  failures in full run: {report['failures']}", flush=True)
        finally:
            if restore:
                self.git("restore", "--source=HEAD", "--", *restore)
            self.features = []

    def time_runs(self):
        for revision in self.profile["timings"]:
            self.git("switch", "--detach", revision)
            directory = self.output / revision
            directory.mkdir()
            head = self.git("rev-parse", "HEAD").strip()
            base = self.git("rev-parse", "HEAD^1").strip()
            owners, downstream, plans, durations = self.prepare(directory, base, head=head)
            if self.profile.get("compare_base_index", False):
                plans["scip_base"], base_metrics = self.base_index_plan(directory, base, head)
                durations.update(base_metrics)
            selection = self.selection(directory, owners, downstream, plans)
            methods = ("full", "path_rules", "scip")
            if "scip_base" in plans:
                methods += ("scip_base",)
            warm = {mode: [] for mode in methods}
            cold = {mode: [] for mode in methods}
            warm_cases = {}
            for mode in methods:
                self.test(directory, f"prime-{mode}", *selection[mode])
            for iteration in range(3):
                order = methods[iteration:] + methods[:iteration]
                for mode in order:
                    cases, seconds = self.test(directory, f"warm-{mode}-{iteration}", *selection[mode])
                    warm[mode].append({"seconds": seconds, "count": len(cases), "failed": sum(cases.values())})
                    if set(cases) != warm_cases.setdefault(mode, set(cases)):
                        raise ValueError(f"selected test identities changed between runs: {mode}")
                for mode in order if iteration == 0 else ():
                    target = directory / f"cold-{mode}-{iteration}-target"
                    cases, seconds = self.test(
                        directory, f"cold-{mode}-{iteration}", *selection[mode], target=target,
                    )
                    cold[mode].append({"seconds": seconds, "count": len(cases), "failed": sum(cases.values())})
                print(revision, "timing round", iteration + 1, flush=True)
            report = {
                "head": head,
                "base": base,
                "selector_seconds": durations,
                "index_size_bytes": (directory / "index.scip").stat().st_size,
                "warm": warm, "cold": cold,
            }
            if "scip_base" in warm_cases:
                from_head = warm_cases["scip"]
                from_base = warm_cases["scip_base"]
                report["base_index_overlap"] = {
                    "shared": len(from_head & from_base),
                    "only_head": len(from_head - from_base),
                    "only_base": len(from_base - from_head),
                }
            self.save(directory / "timings.json", report)


if __name__ == "__main__":
    main()
