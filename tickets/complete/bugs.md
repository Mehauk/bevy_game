- [x] The water expansion is jittery as it toggles squares on/off. — A land cell snapped
      to dry the instant its depth dipped below the render threshold while draining, so a
      film sloshing around that depth flickered on and off every step. A per-cell wet flag
      with an enter/exit band now keeps a cell rendered until it drains past the lower exit
      point, so the wet edge stops toggling. Raw depths stay untouched for gameplay.

- [x] The wake drifted to the wrong angle as the boat sailed. — The trail measured its stride
      against the live head node, which is overwritten with the mover's position every frame,
      so that distance never reached one stride and no new node was ever committed during smooth
      motion; the trail froze and only a jump or a corner could extend it, so the wake detached
      and swung as the mover pulled away from the stale nodes. The stride now measures from the
      last committed node, so a mover gliding in sub-stride steps still lays a trail that
      follows the path it travelled.

- [x] The character free-fell through the world once the camera left it. — Terrain colliders
      streamed around the camera alone, so driving the camera to follow the boat unloaded the
      ground under the character and it dropped into the void (y fell past -11000). The viewer
      now carries a second physics anchor wired to the character, so colliders stay loaded
      around wherever a mover actually stands, not only under the camera.

- [x] The water cut off very sharply at the edges. — At the wet/dry boundary a water vertex
      snapped straight from the surface down to just under the ground, so the shoreline was a
      hard vertical wall. The surface now blends down to the ground over a shallow depth band
      (smoothstep on the flood depth), so the edge tapers instead of cutting off. Deep water
      and dry land are untouched; only the thin boundary softens.
