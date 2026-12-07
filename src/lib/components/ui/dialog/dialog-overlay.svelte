<script lang="ts">
	import { Dialog as DialogPrimitive } from "bits-ui";
	import { cn } from "#lib/utils.js";

	let {
		ref = $bindable(null),
		class: className,
		...restProps
	}: DialogPrimitive.OverlayProps = $props();
</script>

<DialogPrimitive.Overlay
	bind:ref
	data-slot="dialog-overlay"
	class={cn("bg-black/40 supports-backdrop-filter:backdrop-blur-xs fixed inset-0 isolate z-50", className)}
	{...restProps}
/>

<style>
	:global([data-slot='dialog-overlay'][data-open]) {
		animation: overlay-enter 220ms var(--ease-enter) both;
	}

	:global([data-slot='dialog-overlay'][data-closed]) {
		animation: overlay-exit var(--duration-exit) var(--ease-exit) both;
	}

	@keyframes overlay-enter {
		from { opacity: 0; }
		to { opacity: 1; }
	}

	@keyframes overlay-exit {
		to { opacity: 0; }
	}

	@media (prefers-reduced-motion: reduce) {
		:global([data-slot='dialog-overlay']) {
			animation: none !important;
		}
	}
</style>
