#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: check-rust.sh [--fix] [--locked] [--offline] [--no-fmt] [--no-clippy] [-p PACKAGE]... [-- EXTRA_CLIPPY_CARGO_ARGS...]

Defaults (run from the Rust workspace root):
  cargo fmt --all --check
  cargo clippy --workspace --all-targets -- -D warnings

Options:
  --fix          Run cargo fmt --all, then cargo clippy --fix (without -D warnings), then re-run checks
  --locked       Pass --locked to cargo
  --offline      Pass --offline to cargo
  --no-fmt       Skip rustfmt
  --no-clippy    Skip cargo clippy
  -p, --package  Restrict checks to a package (repeatable; clippy omits --workspace)
  --             Pass remaining arguments to cargo clippy before the `-- -D warnings` lint flags

Environment:
  CLIPPY_LINTS   Extra lint flags appended after `-D warnings` (whitespace-separated)
EOF
}

fix=0
locked=0
offline=0
run_fmt=1
run_clippy=1
packages=()
extra_cargo_args=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --fix) fix=1; shift ;;
    --locked) locked=1; shift ;;
    --offline) offline=1; shift ;;
    --no-fmt) run_fmt=0; shift ;;
    --no-clippy) run_clippy=0; shift ;;
    -p|--package)
      [[ $# -ge 2 ]] || { echo "Missing value for $1" >&2; exit 2; }
      packages+=("$2"); shift 2 ;;
    -h|--help) usage; exit 0 ;;
    --)
      shift
      extra_cargo_args=("$@")
      break ;;
    *)
      echo "Unknown argument: $1" >&2
      usage >&2
      exit 2 ;;
  esac
done

cargo_args=()
[[ $locked -eq 1 ]] && cargo_args+=(--locked)
[[ $offline -eq 1 ]] && cargo_args+=(--offline)

pkg_args=()
for pkg in "${packages[@]}"; do
  pkg_args+=(-p "$pkg")
done

run_clippy_once() {
  local extra_lints=()
  if [[ -n "${CLIPPY_LINTS:-}" ]]; then
    read -r -a extra_lints <<< "$CLIPPY_LINTS"
  fi

  local cmd=(cargo clippy "${cargo_args[@]}")
  if [[ ${#pkg_args[@]} -gt 0 ]]; then
    cmd+=("${pkg_args[@]}")
  else
    cmd+=(--workspace)
  fi
  cmd+=(--all-targets "${extra_cargo_args[@]}")
  cmd+=(-- -D warnings "${extra_lints[@]}")
  echo "+ ${cmd[*]}"
  "${cmd[@]}"
}

if [[ $fix -eq 1 ]]; then
  if [[ $run_fmt -eq 1 ]]; then
    fmt_fix_cmd=(cargo fmt)
    [[ ${#pkg_args[@]} -gt 0 ]] && fmt_fix_cmd+=("${pkg_args[@]}") || fmt_fix_cmd+=(--all)
    echo "+ ${fmt_fix_cmd[*]}"
    "${fmt_fix_cmd[@]}"
  fi
  if [[ $run_clippy -eq 1 ]]; then
    fix_cmd=(cargo clippy "${cargo_args[@]}")
    if [[ ${#pkg_args[@]} -gt 0 ]]; then
      fix_cmd+=("${pkg_args[@]}")
    else
      fix_cmd+=(--workspace)
    fi
    fix_cmd+=(--all-targets "${extra_cargo_args[@]}" --fix --allow-dirty --allow-staged --allow-no-vcs)
    echo "+ ${fix_cmd[*]}"
    "${fix_cmd[@]}"
  fi
fi

if [[ $run_fmt -eq 1 ]]; then
  fmt_cmd=(cargo fmt)
  if [[ ${#pkg_args[@]} -gt 0 ]]; then
    fmt_cmd+=("${pkg_args[@]}")
  else
    fmt_cmd+=(--all)
  fi
  fmt_cmd+=(--check)
  echo "+ ${fmt_cmd[*]}"
  "${fmt_cmd[@]}"
fi

if [[ $run_clippy -eq 1 ]]; then
  run_clippy_once
fi
