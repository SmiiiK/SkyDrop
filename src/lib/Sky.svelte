<script lang="ts">
  // Chaque nuage a son propre calque : le système le déplace sans rien redessiner.
  const clouds = [
    { x: 18, y: 104, w: 112, s: 71, d: 0, a: 1 },
    { x: 268, y: 78, w: 128, s: 89, d: -30, a: 0.85 },
    { x: 196, y: 226, w: 84, s: 63, d: -12, a: 0.6 },
    { x: -34, y: 262, w: 104, s: 97, d: -50, a: 0.55 },
  ];
  // Étoiles fixes, réparties sans régularité visible.
  const stars = Array.from({ length: 46 }, (_, i) => ({
    x: (i * 149.3 + 31) % 400,
    y: ((i * i * 37.7 + i * 61) % 340) + 8,
    r: 0.6 + ((i * 7) % 5) * 0.22,
  }));
</script>

<div class="sky" aria-hidden="true">
  <svg class="stars">
    <!-- Le même carré de ciel, répété si l'écran est plus large. -->
    <pattern id="stars" width="400" height="360" patternUnits="userSpaceOnUse">
      {#each stars as s, i (i)}
        <circle cx={s.x} cy={s.y} r={s.r} fill="#fff" opacity={0.45 + (i % 4) * 0.17} />
      {/each}
    </pattern>
    <rect width="100%" height="360" fill="url(#stars)" />
  </svg>
  <svg class="light stars" viewBox="0 0 120 120">
    <path d="M62 40a25 25 0 1 0 22 37a21 21 0 0 1 -22 -37z" fill="#fdf3d2" />
  </svg>
  <svg class="light sun" viewBox="0 0 120 120">
    <circle cx="60" cy="60" r="46" fill="#fff" opacity="0.35" />
    <circle cx="60" cy="60" r="27" fill="#fff3c9" />
  </svg>
  {#each clouds as c, i (i)}
    <svg
      class="cloud"
      viewBox="0 -6 120 60"
      style="left:{c.x / 4}%;top:{c.y}px;width:{c.w}px;--a:{c.a};animation-duration:{c.s}s;animation-delay:{c.d}s"
    >
      <path d="M26 52a20 20 0 0 1 -2 -40a4 4 0 0 0 4 -2a27 27 0 0 1 48 4a4 4 0 0 0 5 2a18 18 0 0 1 14 36z" fill="var(--cloud)" />
    </svg>
  {/each}
  <svg class="hills" viewBox="0 0 400 160" preserveAspectRatio="none">
    <path d="M0 58C60 22 130 18 210 44S340 64 400 30V160H0Z" fill="var(--hill-far)" />
    <path d="M0 46C70 26 130 30 200 33S340 44 400 66V160H0Z" fill="var(--hill-near)" />
  </svg>
</div>

<style>
  .sky {
    position: absolute;
    inset: 0;
    overflow: hidden;
    background: linear-gradient(var(--sky-top), var(--sky-mid) 48%, var(--sky-low) 80%);
  }

  .stars,
  .sun {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }

  /* Le soleil et la lune, toujours à la même distance du bord droit. */
  .light {
    inset: 12px 6px auto auto;
    width: 120px;
    height: 120px;
  }

  .stars {
    opacity: var(--night);
  }

  .sun {
    opacity: var(--day);
  }

  .cloud {
    position: absolute;
    opacity: calc(var(--cloud-alpha) * var(--a));
    will-change: transform;
    animation: drift ease-in-out infinite alternate;
  }

  .hills {
    position: absolute;
    left: 0;
    bottom: var(--bottom, 0px);
    width: 100%;
    height: 160px;
  }

  /* La colline continue derrière la barre de navigation du téléphone. */
  .sky::after {
    content: "";
    position: absolute;
    inset: auto 0 0;
    height: calc(var(--bottom, 0px) + 1px);
    background: var(--hill-near);
  }

  @keyframes drift {
    from {
      transform: translateX(-13px);
    }
    to {
      transform: translateX(13px);
    }
  }

  :global(html.paused) .cloud {
    animation-play-state: paused;
  }

  @media (prefers-reduced-motion: reduce) {
    .cloud {
      animation: none;
    }
  }
</style>
