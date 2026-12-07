<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { EditorView, basicSetup } from 'codemirror'
  import { Compartment, EditorState, Transaction } from '@codemirror/state'
  import { Decoration, MatchDecorator, keymap, placeholder as placeholderText, type Command } from '@codemirror/view'
  import { indentLess, indentMore } from '@codemirror/commands'
  import { acceptCompletion } from '@codemirror/autocomplete'
  import { indentUnit } from '@codemirror/language'
  import { javascript } from '@codemirror/lang-javascript'
  import { scriptCompletions } from './scriptComplete'
  import { openUrl } from '@tauri-apps/plugin-opener'
  import { decorate, refreshVars, varSupport } from './cm'
  import { vars } from './vars.svelte'
  import { jsonc } from './jsonc'
  import { oneDark } from '@codemirror/theme-one-dark'

  let {
    value = $bindable(''),
    readonly = false,
    lang = 'json',
    highlightVars = false,
    links = false,
    placeholder = '',
  }: {
    value?: string
    readonly?: boolean
    lang?: 'json' | 'text' | 'js'
    highlightVars?: boolean
    links?: boolean
    placeholder?: string
  } = $props()

  let el: HTMLDivElement
  let view: EditorView | undefined
  const language = new Compartment()
  const langExt = (l: string) => (l === 'json' ? jsonc : l === 'js' ? [javascript(), scriptCompletions] : [])

  const linkPlugin = decorate(
    new MatchDecorator({
      regexp: /https?:\/\/[^\s"'<>\\`]+/g,
      decoration: (m) => Decoration.mark({ class: 'cm-link', attributes: { 'data-url': m[0] } }),
    }),
  )
  // A plain click opens the link; a drag that selects text does not.
  const linkClick = EditorView.domEventHandlers({
    click(e, view) {
      const url = (e.target as HTMLElement).closest<HTMLElement>('.cm-link')?.dataset.url
      if (!url || !view.state.selection.main.empty) return false
      openUrl(url).catch(() => {})
      return true
    },
  })

  // CodeMirror leaves Tab to the browser, which moves focus out of the editor.
  // Esc then Tab still does that. A read-only editor never takes Tab.
  const tab: Command = (view) => {
    if (view.state.readOnly) return false
    if (acceptCompletion(view)) return true
    if (view.state.selection.ranges.some((r) => !r.empty)) return indentMore(view)
    view.dispatch(view.state.replaceSelection(view.state.facet(indentUnit)), { scrollIntoView: true, userEvent: 'input' })
    return true
  }

  const theme = EditorView.theme(
    {
      '.cm-link': { textDecoration: 'underline', textDecorationColor: 'color-mix(in srgb, currentColor 45%, transparent)', cursor: 'pointer' },
      '.cm-link:hover': { textDecorationColor: 'currentColor' },
      '&': { height: '100%', backgroundColor: 'var(--bg)', fontSize: '12.5px' },
      '.cm-scroller': { fontFamily: 'var(--mono)', lineHeight: '1.55' },
      '.cm-gutters': { backgroundColor: 'var(--bg)', border: 'none', color: 'var(--faint)' },
      '.cm-activeLine, .cm-activeLineGutter': { backgroundColor: 'rgba(255,255,255,0.03)' },
      '&.cm-focused': { outline: 'none' },
      '.cm-placeholder': { color: 'var(--faint)', whiteSpace: 'pre-wrap' },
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
          keymap.of([{ key: 'Tab', run: tab, shift: indentLess }]),
          oneDark,
          theme,
          EditorView.lineWrapping,
          language.of(langExt(lang)),
          highlightVars ? varSupport : [],
          links ? [linkPlugin, linkClick] : [],
          placeholder ? placeholderText(placeholder) : [],
          EditorState.readOnly.of(readonly),
          EditorView.updateListener.of((u) => {
            // A read-only editor only changes when `value` does, so there is nothing to send back.
            if (!u.docChanged || readonly) return
            shown = u.state.doc.toString()
            value = shown
          }),
        ],
      }),
    })
    return () => view?.destroy()
  })

  /** The text last put into or read out of the editor, so a change of `value`
   *  can be spotted without rebuilding the whole document as a string. */
  let shown = untrack(() => value)

  $effect(() => {
    if (view && value !== shown) {
      shown = value
      // A read-only view can't undo, so old documents (whole responses) are kept out of its undo history.
      const annotations = readonly ? Transaction.addToHistory.of(false) : undefined
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: value }, annotations })
    }
  })

  $effect(() => {
    void vars.known
    if (highlightVars) view?.dispatch({ effects: refreshVars.of(null) })
  })

  $effect(() => {
    view?.dispatch({ effects: language.reconfigure(langExt(lang)) })
  })
</script>

<div class="editor" bind:this={el}></div>

<style>
  .editor { height: 100%; overflow: hidden; user-select: text; -webkit-user-select: text; }
</style>
