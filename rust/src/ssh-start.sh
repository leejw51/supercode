# Run in a fresh login only. A client reattaching to a live PTY never runs this.
if [ -n "$1" ]; then
  CDPATH='' cd "$1" || { printf '%s\n' 'Cannot restore the saved SSH folder. Update the remote folder and reconnect.' >&2; exit 1; }
fi
case "${SHELL##*/}" in
  bash)
    PROMPT_COMMAND='printf "\033]1337;CurrentDir=%s\007" "$PWD"'
    export PROMPT_COMMAND
    ;;
  zsh)
    # Load the user's regular startup files, then install a session-local hook.
    sc_dir=$(
      umask 077
      cd -P "$HOME" || exit 1
      for part in .supercode user "$2" vibeshell "$3"; do
        mkdir -p "$part" && [ ! -L "$part" ] && cd -P "$part" || exit 1
      done
      mktemp -d "$PWD/.zsh.XXXXXXXX"
    ) || exit 1
    export SC_ORIGINAL_ZDOTDIR="${ZDOTDIR:-$HOME}" ZDOTDIR="$sc_dir"
    for sc_file in .zshenv .zprofile .zshrc; do
      cat > "$sc_dir/$sc_file" <<'STARTUP'
typeset -g _sc_boot="$ZDOTDIR" _sc_file="${${(%):-%x}:t}"
ZDOTDIR=$SC_ORIGINAL_ZDOTDIR
if [[ $HISTFILE == "$_sc_boot/.zsh_history" ]]; then HISTFILE=$ZDOTDIR/.zsh_history; fi
if [[ -r "$ZDOTDIR/$_sc_file" ]]; then source "$ZDOTDIR/$_sc_file"; fi
SC_ORIGINAL_ZDOTDIR=$ZDOTDIR
if [[ $_sc_file == .zshrc ]]; then
  function _sc_report_dir { printf '\033]1337;CurrentDir=%s\007' "$PWD" }
  precmd_functions+=(_sc_report_dir)
  chpwd_functions+=(_sc_report_dir)
  unset SC_ORIGINAL_ZDOTDIR
else
  ZDOTDIR=$_sc_boot
fi
unset _sc_boot _sc_file
STARTUP
    done
    "$SHELL" -il
    sc_status=$?
    unlink "$sc_dir/.zshenv"
    unlink "$sc_dir/.zprofile"
    unlink "$sc_dir/.zshrc"
    rmdir "$sc_dir"
    exit "$sc_status"
    ;;
esac
exec "${SHELL:-/bin/sh}" -il
