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

## Cumulative changes against a fixed head

For each of the 40 single-commit samples, this comparison retains its original base and moves the head to the pinned workspace revision. The benchmark reuses one head index and test inventory per workspace. These cumulative ranges measure how selection changes as diffs include more commits.

| Workspace | Ranges | Full suite | Owner paths | Paths + downstream | Pion Cargo | Pion SCIP | SCIP reduction |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ripgrep | 16 | 21,680 | 20,932 | 20,932 | 20,932 | 20,465 | 2.2% |
| regex | 12 | 6,900 | 6,659 | 6,805 | 6,805 | 6,740 | 1.0% |
| clap | 12 | 16,932 | 16,775 | 16,901 | 16,901 | 16,653 | 1.5% |

Across all 40 ranges, SCIP selected **43,858** tests versus **44,638** with downstream paths, a **1.7%** reduction. For the widest range in each workspace, both selected the entire suite.

## Optional dependencies in path rules

The same commit inventories also support a wider path baseline. This variant includes all declared optional dependencies in the frozen downstream table, regardless of feature activation. The table sums the runnable tests in the resulting packages. Its counts are derived from the saved inventories or JUnit reports.

| Workspace | Paths with required edges | Paths with all declared edges | Pion SCIP |
| --- | ---: | ---: | ---: |
| ripgrep | 10,710 | 10,710 | 4,125 |
| regex | 4,054 | 4,590 | 2,672 |
| clap | 11,123 | 11,123 | 10,672 |

## Reintroduced regressions

| Workspace | Replays | Failures in full run | Owner paths missed | Paths + downstream missed | Pion Cargo missed | Pion SCIP missed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ripgrep | 6 | 12 | 8 | 0 | 0 | 5 |
| regex | 2 | 2 | 0 | 0 | 0 | 0 |
| clap | 3 | 4 | 0 | 0 | 0 | 0 |

Each replay starts from a passing upstream fix. The benchmark restores the original production code while preserving the upstream regression tests, then runs the full suite and each selection. A miss is a failed test in the full run that the selection did not catch. The comparison uses the nextest binary ID and test name. The ripgrep #3503 replay enables PCRE2 so its regression test exercises the failing path.

In [ripgrep #3630](https://github.com/BurntSushi/ripgrep/pull/3630), downstream paths caught the color-output regression with 607 tests. SCIP ran 140 tests and missed the integration test that launches rg as a child process. In [regex #1394](https://github.com/rust-lang/regex/pull/1394), SCIP caught the parser reuse regression with 170 tests. The downstream path rule ran 222 tests and Pion Cargo ran 487.

## Compiler references and integration-test retention

Two ripgrep regressions were replayed again on nightly-2026-06-04. The cases cover three prior SCIP misses and a control where SCIP caught all five failures. The compiler-reference variant records references during a fresh Cargo check. The integration-test variant keeps the SCIP selection and every nextest integration test in the crates selected by Pion's Cargo graph. All methods run their tests with the same nightly toolchain on the same regressed source. SCIP reuses the indexes from the Rust 1.99.1 replays of those exact source changes.

| Ripgrep regression | Full failures | SCIP tests | SCIP missed | SCIP + integration tests | SCIP + integration missed | Compiler refs tests | Compiler refs missed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [b466c0b](https://github.com/BurntSushi/ripgrep/commit/b466c0b8e53b2f59ca80e611f62f7d5a91a8be5d) | 3 | 110 | 3 | 444 | 2 | 1,131 | 0 |
| [3860ead](https://github.com/BurntSushi/ripgrep/commit/3860ead1e5b8ea614ef417b28f8e0ab869ab91f4) | 5 | 612 | 0 | 612 | 0 | 632 | 0 |

For b466c0b, retaining integration tests caught the failing CLI test. The two macro-generated unit tests still escaped the selection. The compiler-reference plan selected all three failures and ran 1,131 of the 1,258 runnable tests.

| Ripgrep regression | Plain Cargo check | Cargo check with recording | Compiler plan | Records | Record size |
| --- | ---: | ---: | ---: | ---: | ---: |
| [b466c0b](https://github.com/BurntSushi/ripgrep/commit/b466c0b8e53b2f59ca80e611f62f7d5a91a8be5d) | 155.65 s | 134.16 s | 2.66 s | 29 | 9.90 MB |
| [3860ead](https://github.com/BurntSushi/ripgrep/commit/3860ead1e5b8ea614ef417b28f8e0ab869ab91f4) | 155.40 s | 134.71 s | 2.30 s | 29 | 10.00 MB |

The paired checks used separate empty target directories and a shared download cache. Each check was measured once while other work ran on the machine. The elapsed difference includes host variation.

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

Nextest times include the build and test command. Warm times are medians of three rounds after a priming run for each method. Cold times come from one run per method with an empty Cargo target directory and a populated download cache. Planning and indexing were measured separately. The base-index runs use the index of the parent commit and execute the selected tests on the head commit. The timing samples share a machine with other work, so small differences are noisy. Runner setup, index transfer and other CI jobs are outside the measurement. In the two base-index comparisons, the base and head indexes selected identical test identities within each workspace, 213 in regex and 96 in clap.

## GitHub Actions results on Crossbeam and serde_json

These measurements ran on GitHub-hosted Ubuntu 24.04 x64 runners with Rust nightly-2026-06-04. Each workspace contributes eight cumulative diffs ending at its pinned head. A single SCIP index, compiler recording and nextest inventory describe each head. The path baseline follows a frozen table including all declared optional workspace edges.

| Workspace | Ranges | Full | Paths + downstream | SCIP | Compiler refs |
| --- | ---: | ---: | ---: | ---: | ---: |
| [Crossbeam](https://github.com/quantum-box/pion/actions/runs/47100258912/job/144231838286) | 8 | 5,320 | 5,320 | 4,344 | 4,545 |
| [serde_json](https://github.com/quantum-box/pion/actions/runs/47100258912/job/144231838765) | 8 | 1,152 | 1,152 | 1,152 | 1,152 |

Each regression uses the same compiled workspace and feature set for all methods. The fixed revision passes the full suite. The restored revision fails exactly the upstream regression test in an otherwise identical test inventory. The serde_json selections were executed directly. Crossbeam's selections were evaluated using nextest's filtered test inventories and the outcomes of the actual full run. The Crossbeam replay restores the old formatting bodies while keeping the fixed type bounds, and excludes the workspace's benchmark package. The serde_json number-precision replay enables arbitrary precision.

| Regression | Full failures | Path tests | Path misses | SCIP tests | SCIP misses | Compiler ref tests | Compiler ref misses |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Crossbeam cc440fb](https://github.com/quantum-box/pion/actions/runs/47100258912/job/144231838816) | 1 | 659 | 0 | 0 | 1 | 1 | 0 |
| [serde_json 738afeb](https://github.com/quantum-box/pion/actions/runs/47100258912/job/144231838828) | 1 | 147 | 0 | 0 | 1 | 0 | 1 |
| [serde_json 80a5406](https://github.com/quantum-box/pion/actions/runs/47100258912/job/144231838983) | 1 | 141 | 0 | 0 | 1 | 0 | 1 |

Compiler references selected only the failing Crossbeam test. Both reference methods selected zero tests for the two serde_json replays. The compiler wrapper produced records without failure markers in all five jobs.

The [CI workflow](../.github/workflows/public-benchmarks.yml) defines the jobs and uploads the plans, outcomes and logs. The [recorded results](../benchmarks/public/ci-new-workspaces.json) identify the source revisions and CI jobs. The [Crossbeam inverse patch](../benchmarks/public/crossbeam-guard-debug.patch) records the exact formatting changes.

## serde_json before and after the reference fixes

The [paired GitHub Actions run](https://github.com/quantum-box/pion/actions/runs/47103673350) replayed both serde_json regressions with Pion `26f021a` and `844ac16`. For each case both revisions shared one Ubuntu 24.04 runner, the same checkout and feature configuration, and one SCIP index. Each Pion revision recorded fresh compiler references with its matching wrapper. Nextest executed each selection and the full suite. The fixed upstream commits passed, and restoring only `src/number.rs` reproduced one known failing test per case.

Each cell reports **tests selected / failures missed**.

| Regression | Paths + downstream, before → after | SCIP, before → after | Compiler refs, before → after |
| --- | ---: | ---: | ---: |
| Number precision (`738afeb`, `arbitrary_precision`) | 147 / 0 → 147 / 0 | 0 / 1 → 147 / 0 | 0 / 1 → 117 / 0 |
| f32 equality (`80a5406`, default features) | 141 / 0 → 141 / 0 | 0 / 1 → 141 / 0 | 0 / 1 → 26 / 0 |
| Total across both replays | 288 / 0 → 288 / 0 | 0 / 2 → 288 / 0 | 0 / 2 → 143 / 0 |

Compiler references caught both failures with 50.3% fewer test executions than downstream paths. The reduction was 20.4% for number precision and 81.6% for f32 equality.

The precision change is inside the local `deserialize_any!` macro. Its generated methods were disconnected from the changed macro definition. In the f32 equality case, SCIP connects `as_f32` to `eq_f32` but gives no call path from the macro-generated `PartialEq` implementations to the comparison assertions. The compiler knew the generated implementations, but Pion recorded only explicit method calls and paths, leaving out overloaded operators inside `assert_eq!` and `assert_ne!`. It also discarded references to items in the integration target `tests/test.rs`, whose crate name `test` collided with the sysroot crate's name. That removed edges from the test bodies to their runnable descriptors.

The compiler wrapper now records the links from macro definitions to generated items and resolves overloaded binary operators. It checks where a same-named crate came from before filtering sysroot references. The SCIP plan uses the Cargo dependency scope when an attributed production edit leaves the plan empty. In these single-package replays that fallback runs the full suite. The [paired results](../benchmarks/public/ci-serde-json-before-after.json) include the failing test identities, the compiler paths to both tests, and the CI jobs.

## Reproduce

The measurements used Pion 0.1.9 at [48297ba](https://github.com/quantum-box/pion/commit/48297ba67d3d1c2033a8749ff4b569cfd0dd158c), Rust and rust-analyzer 1.99.1, and cargo-nextest 0.9.148 on an Apple M5 Pro with 64 GB RAM. Nextest used eight test threads. Cargo used up to eight build jobs, with two for the compiler-reference replays. The saved [corpus](../benchmarks/public/corpus.json) pins the workspaces and cases. The regex lockfile seed records the registry resolution used in the benchmark. Cargo can adjust workspace entries when checking out earlier regex revisions.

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

For cumulative ranges, add `--fixed-head-history` to the history command. For the broader path baseline, add `--optional-path-edges`. Use a fresh output directory for each configuration. To replay the additional ripgrep variants, build the matching compiler wrapper and supply it to the regression command.

```sh
rustup component add rustc-dev llvm-tools rust-analyzer --toolchain nightly-2026-06-04
cargo +nightly-2026-06-04 build --locked --release --manifest-path driver/Cargo.toml
git clone https://github.com/BurntSushi/ripgrep.git /tmp/pion-bench-ripgrep
wrapper="$(pwd)/driver/target/release/pion-rustc"
python3 scripts/pion-benchmark.py ripgrep /tmp/pion-bench-ripgrep "$binary" /tmp/pion-ripgrep-scip regressions
python3 scripts/pion-benchmark.py ripgrep /tmp/pion-bench-ripgrep "$binary" /tmp/pion-ripgrep-variants regressions \
  --compiler-wrapper "$wrapper" --reuse-scip-from /tmp/pion-ripgrep-scip --build-jobs 2
```

The per-revision measurements are available for [ripgrep](../benchmarks/public/ripgrep.json), [regex](../benchmarks/public/regex.json), and [clap](../benchmarks/public/clap.json). The [cumulative ranges](../benchmarks/public/cumulative.json) use the same pinned heads. The [optional-edge comparison](../benchmarks/public/optional-path-edges.json) and [compiler-reference replays](../benchmarks/public/ripgrep-compiler-variants.json) include their respective per-case data. See [shadow CI](shadow-ci.md) for comparisons with full test outcomes in a pull request.
