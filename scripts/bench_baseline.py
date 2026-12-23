#!/usr/bin/env python3
"""Save this machine's benchmark medians, and compare a later tree with them.

    python3 scripts/bench_baseline.py save      before a change
    python3 scripts/bench_baseline.py compare   after it

Each command runs the benchmarks --runs times (5) and takes each one's median.
Something else running for a few seconds spoils the benchmarks it lands on, so
those are measured again: on `save`, the ones whose runs disagree; on `compare`,
the ones that look slower, which count only when they are slower both times.
The baseline goes to the user's cache (~/.cache/corrosion-bench/), one file
per machine, never to the repository: absolute times don't transfer between
machines. `scripts/bench_ratios.py` holds the bounds that do.

Exit codes: 0 nothing slower; 1 a benchmark is slower than --threshold times
its baseline; 2 the command can't answer (no baseline, another machine's
baseline, or a machine too busy to save one).

Set CARGO_BUILD_TARGET for your host if needed (see the README).
"""

import argparse
import datetime
import json
import os
import pathlib
import platform
import re
import statistics
import subprocess
import sys

# The per-sample paths: 16 voices, and the plugin's own output path. About
# 10 s a run. `--filter .` measures every benchmark.
FILTER = "^(voice_manager_sixteen_voices|plugin_output_path_sixteen_voices|post_processing_chain)"
TIME = re.compile(r"^(\w+)?\s+time:\s+\[\S+ \S+ (\S+) (\S+) \S+ \S+\]")
SCALE = {"ps": 1e-9, "ns": 1e-6, "µs": 1e-3, "us": 1e-3, "ms": 1.0, "s": 1e3}


def refuse(message):
    print(message, file=sys.stderr)
    sys.exit(2)


def cpu_name():
    try:
        for line in open("/proc/cpuinfo", encoding="utf-8"):
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or platform.machine()


def machine():
    return {"host": platform.node(), "cpu": cpu_name()}


def baseline_path(directory, this):
    key = re.sub(r"[^A-Za-z0-9]+", "-", f"{this['host']}-{this['cpu']}").strip("-")
    return directory / f"{key}.json"


def parse(output):
    """Criterion's median per benchmark, in ms. A long name is on the line
    before its time."""
    times, name = {}, None
    for line in output.splitlines():
        match = TIME.match(line)
        if match:
            times[match.group(1) or name] = float(match.group(2)) * SCALE[match.group(3)]
        elif re.fullmatch(r"\w+", line.strip()):
            name = line.strip()
    return times


def measure(args, benchmark_filter):
    command = ["cargo", "bench", "--no-default-features", "--bench", "performance", "--"]
    command += [benchmark_filter, "--noplot", "--sample-size", "10"]
    command += ["--warm-up-time", "0.3", "--measurement-time", "0.7"]
    runs = {}
    for index in range(args.runs):
        result = subprocess.run(command, capture_output=True, text=True)
        if result.returncode:
            refuse(f"cargo bench failed:\n{result.stderr[-2000:]}")
        for name, value in parse(result.stdout).items():
            runs.setdefault(name, []).append(value)
        print(f"run {index + 1} of {args.runs}", file=sys.stderr, flush=True)
    if not runs:
        refuse(f"no benchmark matches {benchmark_filter!r}")
    return runs


def only(names):
    return "^(" + "|".join(names) + ")$"


def spread(values):
    """How far the runs' middle half strays from the median: one run
    disturbed by something else doesn't move it."""
    low, median, high = statistics.quantiles(values, n=4, method="inclusive")
    return max(high / median, median / low)


def commit():
    result = subprocess.run(["git", "describe", "--always", "--dirty"], capture_output=True, text=True)
    return result.stdout.strip() or "unknown"


def save(args, path, this):
    runs = measure(args, args.filter)
    noisy = []
    for attempt in range(3):
        noisy = [name for name in sorted(runs) if spread(runs[name]) > args.threshold]
        if not noisy or attempt == 2:
            break
        print(f"Measuring again, the runs disagree: {', '.join(noisy)}", file=sys.stderr)
        runs.update(measure(args, only(noisy)))
    medians = {name: statistics.median(values) for name, values in runs.items()}
    for name, values in sorted(runs.items()):
        print(f"{name:<48} {medians[name]:9.3f} ms  spread {spread(values):.2f}x")
    if noisy:
        refuse(
            f"Not saved: the runs of {', '.join(noisy)} spread more than {args.threshold}x."
            " Close what else is running and try again."
        )
    path.parent.mkdir(parents=True, exist_ok=True)
    data = {
        "machine": this,
        "commit": commit(),
        "saved": datetime.datetime.now().isoformat(timespec="seconds"),
        "medians_ms": medians,
    }
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    print(f"Saved {path}")


def compare(args, path, this):
    if not path.exists():
        others = sorted(args.dir.glob("*.json")) if args.dir.is_dir() else []
        for other in others:
            owner = json.loads(other.read_text(encoding="utf-8")).get("machine", {})
            print(f"{other.name}: baseline of {owner.get('host')} ({owner.get('cpu')})", file=sys.stderr)
        reason = "only other machines' baselines, listed above" if others else "no baseline"
        refuse(f"Can't compare on {this['host']} ({this['cpu']}): {reason}. Run `save` on the tree to compare with.")
    data = json.loads(path.read_text(encoding="utf-8"))
    if data.get("machine") != this:
        refuse(f"Can't compare: {path} belongs to {data.get('machine')}, and this is {this}.")
    base = data["medians_ms"]
    runs = measure(args, args.filter)

    def ratio(name):
        return statistics.median(runs[name]) / base[name]

    slower = [name for name in sorted(runs) if name in base and ratio(name) > args.threshold]
    if slower:
        print(f"Measuring again, slower: {', '.join(slower)}", file=sys.stderr)
        runs.update(measure(args, only(slower)))
        slower = [name for name in slower if ratio(name) > args.threshold]
    print(f"Baseline: {data['commit']}, saved {data['saved']}")
    for name, values in sorted(runs.items()):
        now = statistics.median(values)
        if name in base:
            flag = "  SLOWER" if name in slower else ""
            print(f"{name:<48} {base[name]:9.3f} -> {now:9.3f} ms  {ratio(name):.2f}x{flag}")
        else:
            print(f"{name:<48} {now:9.3f} ms  not in the baseline")
    if slower:
        print(f"Slower than {args.threshold}x the baseline: {', '.join(slower)}")
        sys.exit(1)
    print(f"Nothing slower than {args.threshold}x the baseline")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=["save", "compare"])
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--threshold", type=float, default=1.25, help="flag above this ratio (default 1.25)")
    parser.add_argument("--filter", default=FILTER, help="Criterion filter, a regular expression")
    cache = pathlib.Path(os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache")
    parser.add_argument("--dir", type=pathlib.Path, default=cache / "corrosion-bench", help="where baselines live")
    args = parser.parse_args()
    if args.runs < 2:
        parser.error("--runs must be at least 2")
    this = machine()
    {"save": save, "compare": compare}[args.command](args, baseline_path(args.dir, this), this)


if __name__ == "__main__":
    main()
