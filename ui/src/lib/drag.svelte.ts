export type DropZone = 'before' | 'after' | 'into'

/** The tree item being dragged and where it would land; shared by every level of the tree. */
export const drag = $state<{ path: string | null; target: { path: string; zone: DropZone } | null }>({
  path: null,
  target: null,
})

export function endDrag() {
  drag.path = drag.target = null
}
