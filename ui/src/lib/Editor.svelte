<script lang="ts">
  import { onMount } from 'svelte'
  import { EditorView, basicSetup } from 'codemirror'
  import { Compartment, EditorState, StateEffect } from '@codemirror/state'
  import { Decoration, MatchDecorator, ViewPlugin, type DecorationSet, type ViewUpdate } from '@codemirror/view'
  import { VAR_RE, vars } from './vars.svelte'
  import { jsonc } from './jsonc'
  import { oneDark } from '@codemirror/theme-one-dark'

  let {
    value = $bindable(''),
    readonly = false,
    lang = 'json',
    highlightVars = false,
  }: { value?: string; readonly?: boolean; lang?: 'json' | 'text'; highlightVars?: boolean } = $props()

  let el: HTMLDivElement
  let view: EditorView | undefined
  const language = new Compartment()
  const langExt = (l: string) => (l === 'json' ? jsonc : [])

  const refreshVars = StateEffect.define<null>()
  const ok = Decoration.mark({ class: 'cm-var-ok' })
  const missing = Decoration.mark({ class: 'cm-var-missing' })
  const matcher = new MatchDecorator({
    regexp: new RegExp(VAR_RE.source, 'g'),
    decoration: (m) => (vars.names.has(m[1].trim()) ? ok : missing),
  })
  const varPlugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet
      constructor(view: EditorView) {
        this.decorations = matcher.createDeco(view)
      }
      update(u: ViewUpdate) {
        const reset = u.transactions.some((t) => t.effects.some((e) => e.is(refreshVars)))
        this.decorations = reset ? matcher.createDeco(u.view) : matcher.updateDeco(u, this.decorations)
      }
    },
    { decorations: (p) => p.decorations },
  )

  const theme = EditorView.theme(
    {
      '.cm-var-ok, .cm-var-ok *': { color: 'var(--green) !important' },
      '.cm-var-missing, .cm-var-missing *': { color: 'var(--red) !important' },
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
          highlightVars ? varPlugin : [],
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
    void vars.names
    if (highlightVars) view?.dispatch({ effects: refreshVars.of(null) })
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
