export function buttonClasses(variant: "primary" | "secondary", size: "md" | "lg" = "md") {
  return [
    "rounded-control inline-flex shrink-0 items-center justify-center gap-2 font-medium whitespace-nowrap",
    size === "md" ? "h-9 px-3.5 text-sm" : "h-11 px-5 text-base",
    variant === "primary" ? "bg-ink text-ink-fg hover:bg-ink/85" : "bg-raised hover:bg-line-strong",
  ].join(" ");
}
