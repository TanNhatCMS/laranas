// Responsive layout mode (Requirements 19.1, 19.3).

export type LayoutMode = 'narrow' | 'wide';

/** Viewport width in CSS pixels below which the Narrow_Layout applies. */
export const NARROW_BREAKPOINT = 640;

export function layoutMode(width: number): LayoutMode {
    return width < NARROW_BREAKPOINT ? 'narrow' : 'wide';
}
