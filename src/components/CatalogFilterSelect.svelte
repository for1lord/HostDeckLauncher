<script lang="ts">
  interface Option { value: string; label: string }
  interface Props {
    label: string;
    value: string;
    options: Option[];
    disabled?: boolean;
    onChange: (value: string) => void;
  }
  let { label, value, options, disabled = false, onChange }: Props = $props();
  let expanded = $state(false);
  let root: HTMLDivElement;
  function choose(next: string) {
    onChange(next);
    expanded = false;
    root.querySelector('button')?.focus({ preventScroll: true });
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="filter-select" role="group" bind:this={root} onkeydown={(event) => {
  if (event.key === 'Escape' && expanded) { event.preventDefault(); event.stopPropagation(); expanded = false; root.querySelector('button')?.focus(); }
}}>
  <button type="button" class="filter-trigger" aria-label={label} aria-expanded={expanded} data-value={value} {disabled} onclick={() => expanded = !expanded}>
    <span>{options.find(option => option.value === value)?.label ?? value}</span><span aria-hidden="true">▾</span>
  </button>
  {#if expanded && !disabled}
    <div class="filter-options" role="group">
      {#each options as option (option.value)}
        <button type="button" class="filter-option" data-value={option.value} aria-pressed={value === option.value} onclick={() => choose(option.value)}>{option.label}</button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .filter-trigger { width:100%; display:flex; align-items:center; justify-content:space-between; gap:var(--space-2); padding:8px 10px; border:1px solid var(--border-subtle); border-radius:8px; background:var(--bg-surface); color:var(--text-primary); text-align:left; cursor:pointer; }
  .filter-trigger:disabled { opacity:.55; cursor:not-allowed; }
  .filter-options { max-height: min(38vh, 250px); overflow-y:auto; overscroll-behavior:contain; padding:3px; margin-top:4px; border:1px solid var(--border-subtle); border-radius:8px; background:var(--bg-surface); }
  .filter-option { display:block; width:100%; padding:7px 9px; border:1px solid transparent; border-radius:7px; background:transparent; color:var(--text-secondary); text-align:left; font-size:12px; cursor:pointer; }
  .filter-option:hover { background:var(--bg-hover); color:var(--text-primary); }
  .filter-option[aria-pressed='true'] { color:var(--accent-primary); border-color:var(--border-strong); background:var(--bg-elevated); font-weight:700; }
</style>
