<script lang="ts">
  import { Switch } from 'bits-ui';

  let {
    checked = $bindable(false),
    disabled = false,
    label,
    title,
    onchange
  }: {
    checked?: boolean;
    disabled?: boolean;
    label: string;
    title?: string;
    onchange?: (checked: boolean) => void;
  } = $props();
</script>

<Switch.Root bind:checked {disabled} {title} aria-label={label} class="switch" onCheckedChange={onchange}>
  <Switch.Thumb class="switch-thumb" />
</Switch.Root>
