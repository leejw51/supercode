set -eu
umask 077
cd -P -- "$HOME" || exit 125
base=$PWD
[ "$base" != / ] || exit 125
for part in .supercode user "$owner" vibeshell "$terminal"; do
  mkdir -p -- "$part" || exit 125
  [[ ! -L "$part" ]] || exit 125
  cd -P -- "$part" || exit 125
  base="$base/$part"
  [[ "$PWD" == "$base" ]] || exit 125
done
work=$PWD
extra=${extra:-}
if [[ -n "$extra" ]]; then
  [[ "$extra" == /* && "$HOME/" != "$extra/"* && "$work/" != "$extra/"* ]] || exit 125
  [[ "$(cd -P -- "$extra" && pwd -P)" == "$extra" ]] || exit 125
  profile="$profile$extra_profile"
fi
toolchain=
for tool in "$HOME"/.rustup/toolchains/stable-*; do
  if [[ -x "$tool/bin/rustc" ]]; then toolchain="$tool"; break; fi
done
if [[ -x /usr/bin/bwrap ]]; then
  rust=()
  if [[ -n "$toolchain" ]]; then rust=(--ro-bind "$toolchain" /rust); fi
  if [[ -n "$extra" ]]; then
    [[ "$extra" != /work/* && "$extra" != /rust/* ]] || exit 125
    rust+=(--bind "$extra" "$extra")
  fi
  exec /usr/bin/bwrap --unshare-all --die-with-parent --new-session --clearenv \
    --ro-bind /usr /usr --ro-bind /bin /bin --ro-bind /lib /lib --ro-bind-try /lib64 /lib64 \
    --dev /dev --proc /proc --tmpfs /tmp --bind "$work" /work "${rust[@]}" --chdir /work \
    --setenv CARGO_HOME /work/.supercode-cargo --setenv HOME /tmp --setenv CARGO_NET_OFFLINE true --setenv PATH /rust/bin:/usr/local/bin:/usr/bin:/bin \
    -- /bin/bash --noprofile --norc -o pipefail -c "$run" </dev/null
elif [[ -x /usr/bin/sandbox-exec ]]; then
  scratch=$(mktemp -d "$work/.tmp.XXXXXXXX")
  trap 'rmdir "$scratch" 2>/dev/null || :' EXIT
  toolchain=${toolchain:-$scratch}
  dev=/Applications/Xcode.app/Contents/Developer
  bin="$dev/Toolchains/XcodeDefault.xctoolchain/usr/bin"
  sdk="$dev/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
  if [[ ! -x "$bin/cc" ]]; then
    bin=/Library/Developer/CommandLineTools/usr/bin
    sdk=/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk
  fi
  /usr/bin/env -i CARGO_HOME="$work/.supercode-cargo" CARGO_NET_OFFLINE=true SDKROOT="$sdk" HOME="$scratch" TMPDIR="$scratch" PATH="$toolchain/bin:$bin:$dev/usr/bin:/usr/bin:/bin:/usr/local/bin:/opt/homebrew/bin" \
    /usr/bin/sandbox-exec -D "WORK=$work" -D "TMP=$scratch" -D "RUST=$toolchain" -D "EXTRA=${extra:-$work}" -p "$profile" \
    /bin/bash --noprofile --norc -o pipefail -c "$run" </dev/null
else
  exit 125
fi
