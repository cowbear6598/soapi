<script lang="ts">
  import Popover from './Popover.svelte'

  interface Props {
    value: string
    options: string[]
    label?: (option: string) => string
    /** Extra classes for an option, also applied to the trigger showing it. */
    optionClass?: (option: string) => string
    grow?: boolean
  }
  let { value = $bindable(), options, label = (o) => o, optionClass = () => '', grow = false }: Props = $props()

  let open = $state(false)
  let active = $state(0)

  function toggle() {
    open = !open
    active = Math.max(0, options.indexOf(value))
  }

  function pick(option: string) {
    value = option
    open = false
  }

  function onkeydown(e: KeyboardEvent) {
    if (!open) {
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
      toggle()
    } else if (e.key === 'ArrowDown') active = (active + 1) % options.length
    else if (e.key === 'ArrowUp') active = (active - 1 + options.length) % options.length
    else if (e.key === 'Enter' || e.key === ' ') pick(options[active])
    else return
    e.preventDefault()
  }
</script>

<Popover bind:open {grow}>
  {#snippet trigger()}
    <button class="trigger {optionClass(value)}" class:open onclick={toggle} {onkeydown}>
      <span class="text">{label(value)}</span>
      <svg viewBox="0 0 10 6" aria-hidden="true"><path d="M1 1l4 4 4-4" /></svg>
    </button>
  {/snippet}
  <div role="listbox">
    {#each options as option, i (option)}
      <button
        class={optionClass(option)}
        class:active={i === active}
        class:selected={option === value}
        role="option"
        aria-selected={option === value}
        onpointerenter={() => (active = i)}
        onclick={() => pick(option)}
      >
        {label(option)}
      </button>
    {/each}
  </div>
</Popover>

<style>
  .trigger { flex: 1; min-width: 0; display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .text { overflow: hidden; text-overflow: ellipsis; }
  .trigger svg { width: 10px; height: 6px; flex-shrink: 0; fill: none; stroke: var(--muted); stroke-width: 1.5; transition: transform 0.12s; }
  .trigger.open { border-color: var(--blue); }
  .trigger.open svg { transform: rotate(180deg); }
  [role='listbox'] { display: contents; }
</style>
