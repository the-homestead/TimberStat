#!/usr/bin/env bash
# Macrobenchmark + memory baseline for perf-scan.
#
# One process per sample, so each sample's peak working set belongs to that scan
# alone. Writes raw output and a summary to benchmarks/results/<UTC stamp>/.
# Stops if any scan's node count differs from its dataset manifest.
#
# Usage:
#   benchmarks/run-macro.sh [-n RUNS] [-w WARMUP] [-c warm|cold] [-m on|off]
#                            [-t "T1,T2,..."] [-o OUTDIR] DATASET...
#
#   -n RUNS    samples per dataset (default 5; the plan requires at least 5)
#   -w WARMUP  discarded warmup scans per dataset before the samples (default 1).
#              The warmup primes the OS metadata cache and the filesystem; its
#              result is checked against the manifest but not written to the runs file.
#   -c LABEL   cache label recorded with each run. This script does NOT flush the
#              OS cache; a "cold" label is only valid after a documented flush.
#   -m off     run without the working-set sampler (sampler-overhead baseline)
#   -t LIST    comma-separated worker-thread counts to sweep, e.g. "1,8,16,32".
#              Empty (default) runs the scanner's default thread count once.
#              Each count writes runs-<dataset>-t<count>.jsonl; the summary keeps
#              one entry per (dataset, threads) pair.
#   -o DIR     output directory (default benchmarks/results/<stamp>)
#
# Environment:
#   PERF_SCAN  path to the perf-scan binary
#              (default: target/release/perf-scan[.exe] in this repo)

set -euo pipefail

RUNS=5
WARMUP=1
CACHE=warm
MEMORY=on
THREADS=""
OUT=""
while getopts "n:w:c:m:t:o:" opt; do
  case "$opt" in
    n) RUNS="$OPTARG" ;;
    w) WARMUP="$OPTARG" ;;
    c) CACHE="$OPTARG" ;;
    m) MEMORY="$OPTARG" ;;
    t) THREADS="$OPTARG" ;;
    o) OUT="$OPTARG" ;;
    *) echo "see header of $0 for usage" >&2; exit 2 ;;
  esac
done
shift $((OPTIND - 1))
if [ "$#" -lt 1 ]; then
  echo "usage: $0 [-n RUNS] [-w WARMUP] [-c warm|cold] [-m on|off] [-t LIST] [-o DIR] DATASET..." >&2
  exit 2
fi
case "$CACHE" in warm|cold) ;; *) echo "cache must be warm or cold" >&2; exit 2 ;; esac
case "$MEMORY" in on|off) ;; *) echo "memory must be on or off" >&2; exit 2 ;; esac
if ! [ "$RUNS" -ge 1 ] 2>/dev/null; then echo "runs must be a positive integer" >&2; exit 2; fi
if ! [ "$WARMUP" -ge 0 ] 2>/dev/null; then echo "warmup scans must be a non-negative integer" >&2; exit 2; fi
threads_list=()
if [ -n "$THREADS" ]; then
  IFS=',' read -r -a threads_list <<< "$THREADS"
  for t in "${threads_list[@]}"; do
    if ! [ "$t" -ge 1 ] 2>/dev/null; then
      echo "thread count must be a positive integer: $t" >&2
      exit 2
    fi
  done
else
  threads_list=("")
fi

REPO="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${PERF_SCAN:-$REPO/target/release/perf-scan}"
if [ -f "$BIN.exe" ]; then BIN="$BIN.exe"; fi
if [ ! -f "$BIN" ]; then
  echo "perf-scan not found at $BIN; run: cargo build -p timberstat-perf --release --bins" >&2
  exit 1
fi

# Native Windows programs need C:/... paths; bash-style /c/... paths are not translated.
to_native() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi
}

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
OUT="${OUT:-$REPO/benchmarks/results/$STAMP}"
mkdir -p "$OUT"

MEMORY_FLAG=""
if [ "$MEMORY" = off ]; then MEMORY_FLAG="--no-memory"; fi

# Method record: what was run, from which tree, with which binary.
{
  echo "stamp_utc=$STAMP"
  echo "commit=$(cd "$REPO" && git rev-parse HEAD)"
  echo "branch=$(cd "$REPO" && git rev-parse --abbrev-ref HEAD)"
  echo "uncommitted_paths=$(cd "$REPO" && git status --porcelain | wc -l | tr -d ' ')"
  echo "binary=$(to_native "$BIN")"
  echo "binary_sha256=$(sha256sum "$BIN" | cut -d' ' -f1)"
  echo "cache_label=$CACHE"
  echo "cache_flush=not performed by this script"
  echo "memory_sampler=$MEMORY"
  echo "warmup_scans_per_dataset=$WARMUP"
  echo "samples_per_dataset=$RUNS"
  echo "thread_sweep=${THREADS:-default}"
  echo "datasets=$*"
} > "$OUT/method.txt"

"$BIN" --env > "$OUT/environment.json"

for id in "$@"; do
  for t in "${threads_list[@]}"; do
    thread_flag=()
    if [ -n "$t" ]; then
      file="$OUT/runs-$id-t$t.jsonl"
      thread_flag=(--threads "$t")
      label="$id (threads $t)"
    else
      file="$OUT/runs-$id.jsonl"
      label="$id"
    fi
    : > "$file"
    for i in $(seq 1 "$WARMUP"); do
      # shellcheck disable=SC2086
      warm="$("$BIN" --dataset "$id" --runs 1 --cache "$CACHE" $MEMORY_FLAG ${thread_flag[@]+"${thread_flag[@]}"})"
      if printf '%s' "$warm" | grep -q '"nodes_match_manifest":false'; then
        echo "dataset $label: warmup scan node count differs from manifest" >&2
        exit 1
      fi
    done
    for i in $(seq 1 "$RUNS"); do
      # shellcheck disable=SC2086
      "$BIN" --dataset "$id" --runs 1 --cache "$CACHE" $MEMORY_FLAG ${thread_flag[@]+"${thread_flag[@]}"} >> "$file"
    done
    if grep -q '"nodes_match_manifest":false' "$file"; then
      echo "dataset $label: scan node count differs from manifest; see $file" >&2
      exit 1
    fi
  done
done

summary_inputs=()
for f in "$OUT"/runs-*.jsonl; do summary_inputs+=("$(to_native "$f")"); done
"$BIN" summarize "${summary_inputs[@]}" > "$OUT/summary.json"
echo "wrote $OUT"
