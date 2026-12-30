# Keystroke

Standalone Three.js study for Vibe Coding. Uses a fixed Rust snippet and the output of its assertion-checked example. The choreography groups short letter pairs and indentation into single beats. No AI requests or session data.

Install the project's web dependencies in rust, plus Chrome, rustc and ffmpeg. Run from this directory:

    node render.cjs movie
    node render.cjs 3.1 7.5

Open /tmp/sc-key-art/Keystroke.html locally. Click to pause or resume and press Space to replay. Movie mode also exports Keystroke.mp4.

The [generic right hand](https://github.com/immersive-web/webxr-input-profiles/tree/main/packages/assets/profiles/generic-hand) from @webxr-input-profiles/assets is mirrored for the left hand. See HAND-LICENSE.md. The browser bundle includes its notice and the Three.js license.
