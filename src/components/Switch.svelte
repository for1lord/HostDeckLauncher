<script lang="ts">
  interface Props {
    checked: boolean;
    label: string;
    onToggle: () => void;
    disabled?: boolean;
    style?: string;
  }

  let { checked, label, onToggle, disabled = false, style }: Props = $props();
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  class="switch"
  class:on={checked}
  {disabled}
  {style}
  onclick={onToggle}
></button>
