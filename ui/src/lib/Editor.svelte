<script lang="ts">
  import { onMount } from 'svelte'
  import { EditorView, basicSetup } from 'codemirror'
  import { Compartment, EditorState } from '@codemirror/state'
  import { json } from '@codemirror/lang-json'
  import { oneDark } from '@codemirror/theme-one-dark'

  let {
    value = $bindable(''),
    readonly = false,
    lang = 'json',
  }: { value?: string; readonly?: boolean; lang?: 'json' | 'text' } = $props()

  let el: HTMLDivElement
  let view: EditorView | undefined
  const language = new Compartment()
  const langExt = (l: string) => (l === 'json' ? json() : [])

  const theme = EditorView.theme(
    {
      '&': { height: '100%', backgroundColor: 'var(--bg)', fontSize: '12.5px' },
      '.cm-scroller': { fontFamily: 'var(--mono)', lineHeight: '1.55' },
      '.cm-gutters': { backgroundColor: 'var(--bg)', border: 'none', color: 'var(--faint)' },
      '.cm-activeLine, .cm-activeLineGutter': { backgroundColor: 'rgba(255,255,255,0.03)' },
      '&.cm-focused': { outline: 'none' },
    },
    { dark: true },
  )

  onMount(() => {
    view = new EditorView({
      parent: el,
      state: EditorState.create({
        doc: value,
        extensions: [
          basicSetup,
          oneDark,
          theme,
          EditorView.lineWrapping,
          language.of(langExt(lang)),
          EditorState.readOnly.of(readonly),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) value = u.state.doc.toString()
          }),
        ],
      }),
    })
    return () => view?.destroy()
  })

  // Push outside changes (e.g. loading another request) into the editor.
  $effect(() => {
    const v = value
    if (view && v !== view.state.doc.toString()) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: v } })
    }
  })

  $effect(() => {
    const l = lang
    view?.dispatch({ effects: language.reconfigure(langExt(l)) })
  })
</script>

<div class="editor" bind:this={el}></div>

<style>
  .editor { height: 100%; overflow: hidden; user-select: text; -webkit-user-select: text; }
</style>
