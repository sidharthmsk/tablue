/** The modifier for shortcuts as people see it: "⌘" on Apple platforms, "Ctrl+" elsewhere. */
export const MOD = /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘' : 'Ctrl+';
