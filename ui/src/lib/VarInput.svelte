<script lang="ts">
  import { onMount } from 'svelte'
  import { ChangeSet, EditorState, Transaction } from '@codemirror/state'
  import { EditorView, keymap, placeholder as placeholderText } from '@codemirror/view'
  import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
  import { acceptCompletion, autocompletion } from '@codemirror/autocomplete'
  import { refreshVars, varSupport } from './cm'
  import { vars } from './vars.svelte'

  // A one-line CodeMirror rather than an <input>, so `{{var}}` colours and
  // suggestions work exactly as in the body editor.
  let {
    value = $bindable(''),
    placeholder = '',
    class: cls = '',
    oninput,
    onenter,
  }: { value?: string; placeholder?: string; class?: string; oninput?: () => void; onenter?: () => void } = $props()

  let el: HTMLDivElement
  let view: EditorView | undefined

  // Pasted line breaks are dropped instead of splitting the value.
  const oneLine = EditorState.transactionFilter.of((tr) => {
    if (!tr.docChanged || tr.newDoc.lines === 1) return tr
    const specs: { from: number; to: number; insert: string }[] = []
    tr.changes.iterChanges((from, to, _f, _t, text) => specs.push({ from, to, insert: text.toString().replace(/\r?\n/g, '') }))
    const changes = ChangeSet.of(specs, tr.startState.doc.length)
    return { changes, selection: tr.startState.selection.map(changes, 1), userEvent: tr.annotation(Transaction.userEvent) }
  })

  const theme = EditorView.theme(
    {
      '&': { flex: '1', minWidth: '0', background: 'var(--panel-2)', border: '1px solid var(--border)', borderRadius: '5px' },
      '&.cm-focused': { outline: 'none', borderColor: 'var(--blue)' },
      '.cm-scroller': { fontFamily: 'inherit', lineHeight: 'inherit', overflowY: 'hidden' },
      '.cm-scroller::-webkit-scrollbar': { display: 'none' },
      '.cm-content': { padding: '5px 0', caretColor: 'var(--text)' },
      '.cm-line': { padding: '0 8px' },
      '.cm-placeholder': { color: 'var(--faint)' },
      '.cm-tooltip': { background: 'var(--panel-2)', border: '1px solid var(--border)', borderRadius: '6px', boxShadow: '0 8px 24px rgba(0,0,0,0.45)' },
      '.cm-tooltip-autocomplete > ul': { fontFamily: 'var(--mono)', fontSize: '12px' },
      '.cm-tooltip-autocomplete > ul > li': { padding: '3px 8px' },
    },
    { dark: true },
  )

  onMount(() => {
    view = new EditorView({
      parent: el,
      state: EditorState.create({
        doc: value,
        extensions: [
          keymap.of([
            { key: 'Enter', run: () => (onenter?.(), true) },
            { key: 'Tab', run: acceptCompletion },
            ...defaultKeymap,
            ...historyKeymap,
          ]),
          history(),
          autocompletion({ icons: false }),
          varSupport,
          oneLine,
          theme,
          placeholderText(placeholder),
          EditorView.contentAttributes.of({ spellcheck: 'false', autocapitalize: 'off', autocorrect: 'off' }),
          EditorView.updateListener.of((u) => {
            if (!u.docChanged) return
            value = u.state.doc.toString()
            oninput?.()
          }),
        ],
      }),
    })
    return () => view?.destroy()
  })

  $effect(() => {
    const v = value ?? ''
    if (view && v !== view.state.doc.toString()) view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: v } })
  })

  $effect(() => {
    void vars.known
    view?.dispatch({ effects: refreshVars.of(null) })
  })
</script>

<div class="var-input {cls}" bind:this={el}></div>

<style>
  .var-input { display: flex; flex: 1; min-width: 0; user-select: text; -webkit-user-select: text; }
</style>
