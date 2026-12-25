#!/usr/bin/env bash
# Uses the window program named by the arguments as a person would, under an X server without OpenGL:
# writes two slides, saves, reopens, changes one, exports a PDF, runs the show and checks the files.
set -euo pipefail
export LANG=id_ID.UTF-8
dir=$(mktemp -d)
cd "$dir"
"$@" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; rm -rf "$dir"' EXIT
win=$(timeout 60 xdotool search --sync --onlyvisible --name 'Ruztpi DeckCraft' | head -n1)
xdotool windowfocus --sync "$win"

# The task bar finds the menu entry by the class and shows the icon of the window.
xprop -id "$win" WM_CLASS | grep -F '"ruztpi-deckcraft"'
[[ $(xprop -id "$win" -notype 32c _NET_WM_ICON | wc -c) -gt 1000 ]]

fail() {
  echo "$1" >&2
  if [[ -n ${X11_PREVIEW:-} ]]; then import -window root "$X11_PREVIEW"; fi
  exit 1
}
saved() { # file
  for _ in {1..300}; do
    if [[ -s $1 ]]; then return; fi
    sleep 0.1
  done
  fail "$1 was not saved"
}
windows() { xdotool search --onlyvisible --class ruztpi-deckcraft | wc -l; }
words() { xdotool type --delay 8 -- "$1"; }

# Tab selects the title, and typing puts text in it.
xdotool key Tab
words 'Rapat Desa'
xdotool key Escape Escape ctrl+m Return Tab
words 'Agenda'
xdotool key Escape Tab
words 'Pembukaan'
xdotool key Return Tab
words 'Doa bersama'
xdotool key ctrl+s
words pertama.pptx
xdotool key Return
saved pertama.pptx
xdotool key ctrl+w ctrl+o
words pertama.pptx
xdotool key Return
xdotool key Tab
words 'Rapat Desa 2027'
xdotool key Escape F12 ctrl+a
words kedua.pptx
xdotool key Return
saved kedua.pptx
xdotool key F12 ctrl+a
words ketiga.odp
xdotool key Return
saved ketiga.odp
xdotool key ctrl+w ctrl+o
words ketiga.odp
xdotool key Return
python3 - <<'PY'
import re
from zipfile import ZipFile

def texts(name, part):
    with ZipFile(name) as deck:
        xml = deck.read(f'ppt/slides/slide{part}.xml').decode()
    return re.findall('<a:t>([^<]*)</a:t>', xml), xml

assert texts('pertama.pptx', 1)[0] == ['Rapat Desa'], texts('pertama.pptx', 1)
body, xml = texts('pertama.pptx', 2)
assert body == ['Agenda', 'Pembukaan', 'Doa bersama'], body
assert 'lvl="1"' in xml, xml
assert texts('kedua.pptx', 1)[0] == ['Rapat Desa 2027'], texts('kedua.pptx', 1)
assert texts('kedua.pptx', 2)[0] == body, texts('kedua.pptx', 2)
with ZipFile('ketiga.odp') as deck:
    assert deck.infolist()[0].filename == 'mimetype', deck.namelist()
    page = deck.read('content.xml').decode()
assert all(t in page for t in ['Rapat Desa 2027'] + body), page
print('The reopened presentation kept its text and took the change')
PY

# The show has a window of its own over the whole screen, and Esc closes it.
xdotool key F5
for _ in {1..300}; do
  if [[ $(windows) -gt 1 ]]; then break; fi
  sleep 0.1
done
[[ $(windows) -gt 1 ]] || fail 'The show did not start'
if [[ -n ${X11_PREVIEW:-} ]]; then sleep 2; import -window root "${X11_PREVIEW%.png}-show.png"; fi
xdotool key space
sleep 1
xdotool key Escape
for _ in {1..300}; do
  if [[ $(windows) -eq 1 ]]; then break; fi
  sleep 0.1
done
[[ $(windows) -eq 1 ]] || fail 'The show did not end'
echo 'The show started and ended'
grep -E '^Vm(RSS|HWM):' "/proc/$pid/status"

# Export PDF is E in the file menu.
xdotool key alt+b e ctrl+a
words slide.pdf
xdotool key Return
saved slide.pdf
[[ $(head -c 5 slide.pdf) = %PDF- ]]
sleep 1
if [[ -n ${X11_PREVIEW:-} ]]; then import -window "$win" "$X11_PREVIEW"; fi
kill -0 "$pid"
grep -E '^Vm(RSS|HWM):' "/proc/$pid/status"
