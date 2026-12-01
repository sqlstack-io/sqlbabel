#!/usr/bin/env bash
# Builds with maturin installed from PyPI, for when PyO3/maturin-action can't download maturin from
# GitHub releases. MATURIN_VERSION is the version the action is pinned to. A Linux wheel builds in
# the manylinux_2_28 image the action builds in, with the same mounts and DuckDB object cache, so it
# carries the same platform tag; macOS and Windows wheels and sdists build on the host, with the
# environment earlier steps exported. Rust is the toolchain rust-toolchain.toml pins, selected with
# RUSTUP_TOOLCHAIN as the action's override does, so rustup installs none of the file's other
# components. Runs in the package's directory.
# Usage: maturin_from_pypi.sh build|sdist [maturin arguments...]; a build reads TARGET (x86_64 or aarch64).
set -euo pipefail

: "${MATURIN_VERSION:?MATURIN_VERSION names the maturin version to install}"
command=$1
shift
echo "::warning::maturin-action failed; building with maturin ${MATURIN_VERSION} from PyPI"
# The pattern ignores a carriage return, as Windows checks the file out with CRLF line endings.
toolchain="$(sed -n 's/^channel *= *"\([^"]*\)".*/\1/p' "${GITHUB_WORKSPACE}/rust-toolchain.toml")"
: "${toolchain:?no channel in rust-toolchain.toml}"
export RUSTUP_TOOLCHAIN="${toolchain}"

if [[ "${RUNNER_OS}" == Linux && "${command}" == build ]]; then
	# The action's container pipes this download into tar without curl -f, so its log never shows
	# what came back. Fetch it once more and log the status, and the body when it is short.
	asset="https://github.com/PyO3/maturin/releases/download/v${MATURIN_VERSION}/maturin-${TARGET}-unknown-linux-musl.tar.gz"
	probe="$(mktemp)"
	# Only the host is logged: the final URL is a signed download link.
	curl -sSL -o "${probe}" -w 'maturin asset: HTTP %{http_code}, %{size_download} bytes from %{url_effective}\n' "${asset}" \
		| sed -E 's#(from https://[^/]+)/.*#\1#' || true
	if (( $(wc -c < "${probe}") < 4096 )); then head -c 2000 "${probe}"; echo; fi
	rm -f "${probe}"
	# MATURIN_DOCKER_OPTIONS mounts Cargo's git checkouts, as it does for the action.
	# shellcheck disable=SC2086
	exec docker run --rm -v "${GITHUB_WORKSPACE}:${GITHUB_WORKSPACE}" -w "${PWD}" ${MATURIN_DOCKER_OPTIONS:-} \
		-e GITHUB_WORKSPACE -e CARGO_TERM_COLOR -e MATURIN_VERSION -e RUSTUP_TOOLCHAIN \
		-e CMAKE_C_COMPILER_LAUNCHER -e CMAKE_CXX_COMPILER_LAUNCHER -e SCCACHE_DIR -e SCCACHE_CACHE_SIZE \
		"quay.io/pypa/manylinux_2_28_${TARGET}:latest" bash -euo pipefail -c '
			curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
			export PATH="${HOME}/.cargo/bin:/opt/python/cp312-cp312/bin:${PATH}"
			rustup toolchain install "${RUSTUP_TOOLCHAIN}" --profile minimal
			python3.12 -m pip install --disable-pip-version-check "maturin==${MATURIN_VERSION}"
			exec maturin "$@"' maturin build --manylinux 2_28 --target "${TARGET}-unknown-linux-gnu" "$@"
fi

python=python
command -v python > /dev/null || python=python3
"${python}" -m venv "${RUNNER_TEMP}/maturin-pypi"
venv_python="${RUNNER_TEMP}/maturin-pypi/bin/python"
[[ -x "${venv_python}" ]] || venv_python="${RUNNER_TEMP}/maturin-pypi/Scripts/python.exe"
"${venv_python}" -m pip install --disable-pip-version-check "maturin==${MATURIN_VERSION}"

if [[ "${command}" == sdist ]]; then
	exec "${venv_python}" -m maturin sdist "$@"
fi
case "${RUNNER_OS}-${TARGET}" in
	macOS-x86_64) triple=x86_64-apple-darwin ;;
	macOS-aarch64) triple=aarch64-apple-darwin ;;
	Windows-x86_64) triple=x86_64-pc-windows-msvc ;;
	*) echo "no host fallback for ${RUNNER_OS} ${TARGET}" >&2; exit 1 ;;
esac
rustup toolchain install "${toolchain}" --profile minimal
rustup target add --toolchain "${toolchain}" "${triple}"
exec "${venv_python}" -m maturin build --target "${triple}" "$@"
