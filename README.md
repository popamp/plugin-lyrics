# Lyrics for Popamp

A [Popamp](https://github.com/popamp/popamp) panel plug-in: the lyrics of
the track that plays, under its cover, with the line being sung lit.

When a track starts, the plug-in asks [LRCLIB](https://lrclib.net) for
its lyrics: first for that exact track (artist, title, album and
length), then for the same song on any album. LRCLIB's lyrics are timed,
so the player lights each line as it is sung and keeps it in sight;
turn the wheel to read ahead, and the panel follows again once the lit
line is back in sight. When LRCLIB has nothing, it asks
[lyrics.ovh](https://lyrics.ovh), whose lyrics are plain text, shown
without lighting. For an internet radio station it searches by what the
station says it plays, `Artist - Title`.

The line under the cover says where the lyrics came from; a spinner
beside it turns while the plug-in searches. When the track changes, the
last track's lyrics go at once and the panel says Searching… until the
new ones come. Again searches once more,
after you fixed a track's tags, say.

## Saving the lyrics

On a slow or metered connection, turn on **Save lyrics beside the
track** on the plug-in's page in Preferences (it is off at first). The
lyrics it finds are then written beside the track, `Song.lrc` beside
`Song.flac`, and read from there the next time: no search at all. The
file is plain LRC, which other players read too. Lyrics already beside
a track, saved by another program, say, are read with the setting off as
well. Again searches the sites past the file, and with the setting on
writes what it found in its place.

The plug-in only searches and sends the lines. The panel is drawn by
Popamp in your skin's font and colours, the cover is the one Popamp
finds for the track (in its tags or its folder), and the lighting is
done by the player as the track plays, so the plug-in is called once a
track. It may connect only to `lrclib.net` and `api.lyrics.ovh`, and
nothing else. Of files it may touch only the `.lrc` beside the track
that plays, through the player, which allows no other kind of file and
no other place; it runs no programs. Nothing is written into your audio
files.

## Install

You need Popamp 1.4.0 or newer with plug-ins (Popamp Plus). Clone it into
Popamp's plug-ins folder:

```sh
git clone https://github.com/popamp/plugin-lyrics ~/.local/share/popamp/plugins/lyrics
```

The folder must be called `lyrics`, the plug-in's id. Then in Popamp:
Options > Plug-ins…, tick Lyrics, allow its two
addresses and the `.lrc` files beside your tracks, and press OK. It opens from the main menu.

To update: `git pull` in that folder.

## Build

```sh
rustup target add wasm32-unknown-unknown   # once
./build.sh                                 # writes plugin.wasm
cargo test                                 # the LRC reader and the search
```

`src/lib.rs` is the plug-in's two calls, `on_track` and `on_command`,
described in
[popamp-plugin-api](https://github.com/popamp/popamp-plugin-api).
`src/lrc.rs` reads LRC (timed lines, several times on a line, the
offset, word times) and `src/search.rs` what to ask the sites and what
their answers say; both are plain Rust, tested natively. The panel is
`panel/panel.toml`, in the language of Popamp's skins.

## License

MIT or Apache-2.0, at your choice. The lyrics belong to their authors;
LRCLIB and lyrics.ovh are run by others, and the plug-in only asks them.
