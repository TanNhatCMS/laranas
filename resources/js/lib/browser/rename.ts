export type RenameError = 'empty' | 'duplicate';

export type RenameResult = { ok: true; name: string } | { ok: false; error: RenameError };

/**
 * Validates an inline name: not empty after trimming and not equal to a
 * sibling name. `siblingNames` must exclude the item being renamed.
 */
export function validateRename(name: string, siblingNames: readonly string[]): RenameResult {
    const trimmed = name.trim();
    if (trimmed === '') return { ok: false, error: 'empty' };
    if (siblingNames.includes(trimmed)) return { ok: false, error: 'duplicate' };
    return { ok: true, name: trimmed };
}
