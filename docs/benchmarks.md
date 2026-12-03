# Pion selection benchmarks

This benchmark compares path rules with Pion on public Rust workspaces. It measures how many tests each method selects, which failures it catches when a fixed regression is reintroduced, and how much time it takes to plan and run the selection.

## Selection by commit

| Workspace | Diffs | Full suite | Owner paths | Paths + downstream | Pion Cargo | Pion SCIP | SCIP reduction vs. downstream paths |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ripgrep | 16 | 20,854 | 6,619 | 10,710 | 9,850 | 4,125 | 61.5% |
| regex | 12 | 6,886 | 3,255 | 4,054 | 4,590 | 2,672 | 34.1% |
| clap | 12 | 16,650 | 10,930 | 11,123 | 10,833 | 10,672 | 4.1% |

| Workspace | Median paths + downstream | Median Pion Cargo | Median Pion SCIP |
| --- | ---: | ---: | ---: |
| ripgrep | 632.0 | 605.0 | 140.0 |
| regex | 343.5 | 344.0 | 191.5 |
| clap | 1,329.0 | 1,292.0 | 1,259.0 |

For each workspace, the benchmark takes the most recent first-parent commits that touched Rust files at a pinned revision. Each diff compares a commit to its first parent. Counts use runnable, non-ignored nextest tests under the workspace's default configuration. The ripgrep counts come from full-suite JUnit reports. The regex and clap counts come from compiled nextest inventories. Their history counts measure selection size.

The owner path rule maps a changed file to a crate by prefix. The downstream path rule also runs every crate that depends on the owner according to a table frozen at the pinned revision. The table follows required normal and build dependencies, plus each crate's own required development dependencies. The path rules send shared or unclassified changes to the full suite and skip recognized standalone docs and licenses. Both models are defined for this benchmark. Pion resolves each revision's Cargo graph, and the SCIP mode then uses a rust-analyzer index from that revision to select individual tests.

## Reintroduced regressions

| Workspace | Replays | Failures in full run | Owner paths missed | Paths + downstream missed | Pion Cargo missed | Pion SCIP missed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ripgrep | 6 | 12 | 8 | 0 | 0 | 5 |
| regex | 2 | 2 | 0 | 0 | 0 | 0 |
| clap | 3 | 4 | 0 | 0 | 0 | 0 |

Each replay starts from a passing upstream fix. The benchmark restores the original production code while preserving the upstream regression tests, then runs the full suite and each selection. A miss is a failed test in the full run that the selection did not catch. The comparison uses the nextest binary ID and test name. The ripgrep #3503 replay enables PCRE2 so its regression test exercises the failing path.

In [ripgrep #3630](https://github.com/BurntSushi/ripgrep/pull/3630), downstream paths caught the color-output regression with 607 tests. SCIP ran 140 tests and missed the integration test that launches rg as a child process. In [regex #1394](https://github.com/rust-lang/regex/pull/1394), SCIP caught the parser reuse regression with 170 tests. The downstream path rule ran 222 tests and Pion Cargo ran 487.

## Time and index reuse

| Workspace and diff | Method | Tests run | Warm median | Cold run | Plan | Index build |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| [ripgrep 3e85c6c](https://github.com/BurntSushi/ripgrep/commit/3e85c6c148fdce38a99ceeb9d2780dc7b03b4a4f) | Full suite | 1,355 | 11.88 s | 43.31 s | — | — |
| [ripgrep 3e85c6c](https://github.com/BurntSushi/ripgrep/commit/3e85c6c148fdce38a99ceeb9d2780dc7b03b4a4f) | Paths + downstream | 607 | 8.83 s | 32.98 s | 0.035 s | — |
| [ripgrep 3e85c6c](https://github.com/BurntSushi/ripgrep/commit/3e85c6c148fdce38a99ceeb9d2780dc7b03b4a4f) | Pion SCIP head | 140 | 5.94 s | 23.75 s | 0.779 s | 21.53 s |
| [ripgrep 4961cab](https://github.com/BurntSushi/ripgrep/commit/4961cab7c2b31106e03b1925c1600d3f16582bf8) | Full suite | 1,269 | 9.18 s | 28.37 s | — | — |
| [ripgrep 4961cab](https://github.com/BurntSushi/ripgrep/commit/4961cab7c2b31106e03b1925c1600d3f16582bf8) | Paths + downstream | 480 | 5.58 s | 21.13 s | 0.042 s | — |
| [ripgrep 4961cab](https://github.com/BurntSushi/ripgrep/commit/4961cab7c2b31106e03b1925c1600d3f16582bf8) | Pion SCIP head | 480 | 4.12 s | 25.90 s | 0.610 s | 88.23 s |
| [regex 8a2716b](https://github.com/rust-lang/regex/commit/8a2716b0eeecdc310e1755e851adf5e2c315c030) | Full suite | 575 | 19.64 s | 72.94 s | — | — |
| [regex 8a2716b](https://github.com/rust-lang/regex/commit/8a2716b0eeecdc310e1755e851adf5e2c315c030) | Paths + downstream | 222 | 1.58 s | 22.06 s | 0.075 s | — |
| [regex 8a2716b](https://github.com/rust-lang/regex/commit/8a2716b0eeecdc310e1755e851adf5e2c315c030) | Pion SCIP head | 213 | 1.37 s | 21.20 s | 0.401 s | 44.24 s |
| [regex 8a2716b](https://github.com/rust-lang/regex/commit/8a2716b0eeecdc310e1755e851adf5e2c315c030) | Pion SCIP base | 213 | 1.25 s | 27.36 s | 0.279 s | 31.85 s |
| [clap 3443000](https://github.com/clap-rs/clap/commit/34430008f695f43d37364ce47cce5156febb1c52) | Full suite | 1,411 | 4.59 s | 39.48 s | — | — |
| [clap 3443000](https://github.com/clap-rs/clap/commit/34430008f695f43d37364ce47cce5156febb1c52) | Paths + downstream | 96 | 1.58 s | 16.55 s | 0.049 s | — |
| [clap 3443000](https://github.com/clap-rs/clap/commit/34430008f695f43d37364ce47cce5156febb1c52) | Pion SCIP head | 96 | 1.29 s | 13.23 s | 0.678 s | 36.87 s |
| [clap 3443000](https://github.com/clap-rs/clap/commit/34430008f695f43d37364ce47cce5156febb1c52) | Pion SCIP base | 96 | 1.25 s | 13.80 s | 0.863 s | 60.19 s |

Nextest times include the build and test command. Warm times are medians of three rounds after a priming run for each method. Cold times come from one run per method with an empty Cargo target directory and a populated download cache. Planning and indexing were measured separately. The base-index runs use the index of the parent commit and execute the selected tests on the head commit. The timing samples share a machine with other work, so small differences are noisy. Runner setup, index transfer and other CI jobs are outside the measurement. In the sample of two diffs, the base and head indexes selected identical test identities within each workspace, 213 in regex and 96 in clap.

## Reproduce

The measurements used Pion 0.1.9 at [48297ba](https://github.com/quantum-box/pion/commit/48297ba67d3d1c2033a8749ff4b569cfd0dd158c), Rust and rust-analyzer 1.99.1, and cargo-nextest 0.9.148 on an Apple M5 Pro with 64 GB RAM. Cargo and nextest used eight workers each. The saved [corpus](../benchmarks/public/corpus.json) pins the workspaces and cases. Its regex lockfile seed records the registry resolution used in the benchmark. Cargo can adjust workspace entries when checking out earlier regex revisions.

From a Pion checkout, build the CLI and clone the workspace you want to measure. Use a clean, disposable clone with enough history for the pinned revision and its parents. The script leaves the per-revision inventories or JUnit reports, plans, filters and timings in the specified output directory.

```sh
rustup component add rust-analyzer --toolchain 1.99.1
cargo +1.99.1 build --locked --release --bin cargo-pion
git clone https://github.com/rust-lang/regex.git /tmp/pion-bench-regex
binary="$(pwd)/target/release/cargo-pion"
python3 scripts/pion-benchmark.py regex /tmp/pion-bench-regex "$binary" /tmp/pion-regex-history history
python3 scripts/pion-benchmark.py regex /tmp/pion-bench-regex "$binary" /tmp/pion-regex-regressions regressions
python3 scripts/pion-benchmark.py regex /tmp/pion-bench-regex "$binary" /tmp/pion-regex-timings timings
```

The per-revision measurements are available for [ripgrep](../benchmarks/public/ripgrep.json), [regex](../benchmarks/public/regex.json), and [clap](../benchmarks/public/clap.json). See [shadow CI](shadow-ci.md) for comparisons with full test outcomes in a pull request.
