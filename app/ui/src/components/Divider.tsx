// A line between two things, to drag: it makes one bigger and the other
// smaller. Double-click puts them back as they were at first.

export function Divider(props: {
  /** `x` is dragged left and right, `y` up and down. */
  axis: 'x' | 'y';
  class?: string;
  /** A drag began: keep what the sizes are now. */
  onStart: () => void;
  /** How far the pointer is from where the drag began, in px. */
  onMove: (moved: number) => void;
  onEnd?: () => void;
  onReset?: () => void;
}) {
  const down = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const line = e.currentTarget as HTMLElement;
    const at = (p: PointerEvent) => (props.axis === 'x' ? p.clientX : p.clientY);
    const from = at(e);
    line.setPointerCapture(e.pointerId);
    // While it is dragged nothing else takes the pointer: no text is selected, no terminal reads it.
    document.body.dataset.dragging = props.axis;
    props.onStart();
    const move = (m: PointerEvent) => props.onMove(at(m) - from);
    const up = () => {
      line.removeEventListener('pointermove', move);
      line.removeEventListener('pointerup', up);
      line.removeEventListener('pointercancel', up);
      delete document.body.dataset.dragging;
      props.onEnd?.();
    };
    line.addEventListener('pointermove', move);
    line.addEventListener('pointerup', up);
    line.addEventListener('pointercancel', up);
  };
  return (
    // biome-ignore lint/a11y/useSemanticElements: an <hr> can't be dragged
    <div
      role="separator"
      aria-orientation={props.axis === 'x' ? 'vertical' : 'horizontal'}
      class={`divider ${props.class ?? ''}`}
      data-axis={props.axis}
      onPointerDown={down}
      onDblClick={() => props.onReset?.()}
    />
  );
}
