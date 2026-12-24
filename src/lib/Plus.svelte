<script lang="ts">
  // Le grand « + » : là où l'on choisit ses fichiers au lieu de les glisser.
  type Props = { label: string; hint: string; onclick: () => void };
  let { label, hint, onclick }: Props = $props();
</script>

<button class="touch" {onclick}>
  <span class="plus"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5V19M5 12H19" /></svg></span>
  <strong>{label}</strong>
  <span>{hint}</span>
</button>

<style>
  .touch {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    border-radius: 28px;
  }

  .touch strong {
    font-size: 19px;
  }

  .touch > span:last-child {
    color: var(--ink-soft);
  }

  .plus {
    width: 66px;
    height: 66px;
    margin-bottom: 10px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--accent);
    transition: transform 0.12s;
  }

  .touch:active .plus {
    transform: scale(0.93);
  }

  .plus svg {
    width: 32px;
    height: 32px;
    fill: none;
    stroke: var(--on-accent);
    stroke-width: 2.2;
    stroke-linecap: round;
  }
</style>
