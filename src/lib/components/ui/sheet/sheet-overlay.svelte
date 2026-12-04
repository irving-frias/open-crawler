<script lang="ts">
	import { Dialog as SheetPrimitive } from "bits-ui";
	import { cn } from "#lib/utils.js";

	let {
		ref = $bindable(null),
		class: className,
		...restProps
	}: SheetPrimitive.OverlayProps = $props();
</script>

<SheetPrimitive.Overlay
	bind:ref
	data-slot="sheet-overlay"
	class={cn(
		"fixed inset-0 z-50 bg-black/40 supports-backdrop-filter:backdrop-blur-xs",
		className
	)}
	{...restProps}
/>

<style>
	:global([data-slot='sheet-overlay'][data-open]) {
		animation: sheet-overlay-enter 220ms var(--ease-enter) both;
	}

	:global([data-slot='sheet-overlay'][data-closed]) {
		animation: sheet-overlay-exit var(--duration-exit) var(--ease-exit) both;
	}

	@keyframes sheet-overlay-enter {
		from { opacity: 0; }
		to { opacity: 1; }
	}

	@keyframes sheet-overlay-exit {
		to { opacity: 0; }
	}

	@media (prefers-reduced-motion: reduce) {
		:global([data-slot='sheet-overlay']) {
			animation: none !important;
		}
	}
</style>
