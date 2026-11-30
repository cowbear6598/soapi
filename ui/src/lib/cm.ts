import { EditorState, StateEffect, type StateEffectType } from '@codemirror/state'
import { Decoration, EditorView, MatchDecorator, ViewPlugin, type DecorationSet, type ViewUpdate } from '@codemirror/view'
import type { CompletionContext, CompletionResult } from '@codemirror/autocomplete'
import { completeVar, OPEN_VAR_RE, suggest, VAR_RE, vars } from './vars.svelte'

/** Decorations from `matcher`, rebuilt from scratch when a transaction carries `reset`. */
export function decorate(matcher: MatchDecorator, reset?: StateEffectType<null>) {
  return ViewPlugin.fromClass(
    class {
      decorations: DecorationSet
      constructor(view: EditorView) {
        this.decorations = matcher.createDeco(view)
      }
      update(u: ViewUpdate) {
        const full = reset && u.transactions.some((t) => t.effects.some((e) => e.is(reset)))
        this.decorations = full ? matcher.createDeco(u.view) : matcher.updateDeco(u, this.decorations)
      }
    },
    { decorations: (p) => p.decorations },
  )
}

/** Dispatch when `vars.known` changes, so `{{var}}` colours are recomputed. */
export const refreshVars = StateEffect.define<null>()

const ok = Decoration.mark({ class: 'cm-var-ok' })
const missing = Decoration.mark({ class: 'cm-var-missing' })

function varCompletions(ctx: CompletionContext): CompletionResult | null {
  const m = ctx.matchBefore(OPEN_VAR_RE)
  if (!m) return null
  return {
    from: m.from + 2,
    filter: false,
    options: suggest(m.text.slice(2)).map(([label, v]) => ({
      label,
      detail: v,
      apply: (view: EditorView, _c: unknown, from: number, to: number) => {
        const insert = completeVar(label, view.state.sliceDoc(to, to + 2))
        view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + label.length + 2 }, userEvent: 'input.complete' })
      },
    })),
  }
}

/** `{{var}}` colouring plus name suggestions after `{{` (needs `autocompletion()` in the editor). */
export const varSupport = [
  decorate(
    new MatchDecorator({ regexp: new RegExp(VAR_RE.source, 'g'), decoration: (m) => (vars.known.has(m[1].trim()) ? ok : missing) }),
    refreshVars,
  ),
  EditorState.languageData.of(() => [{ autocomplete: varCompletions }]),
  EditorView.theme({
    '.cm-var-ok, .cm-var-ok *': { color: 'var(--green) !important' },
    '.cm-var-missing, .cm-var-missing *': { color: 'var(--red) !important' },
  }),
]
