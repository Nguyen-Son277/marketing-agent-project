import type { ReactNode } from 'react'

/** Decorative brand mark paired with the application title or screen heading. */
export function Logo({ size = 32 }: { readonly size?: number }): ReactNode {
  return (
    <img
      className="brand-logo"
      src="/brand/logo.svg"
      width={size}
      height={size}
      alt=""
      aria-hidden="true"
    />
  )
}
