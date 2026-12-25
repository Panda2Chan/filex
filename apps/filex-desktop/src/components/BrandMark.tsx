export function BrandMark({ className = 'w-6 h-6' }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 64 64"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      className={className}
      aria-label="FileX"
    >
      <defs>
        <radialGradient id="fx-bg" cx="70%" cy="22%" r="85%">
          <stop offset="0%" stopColor="#22354A" />
          <stop offset="100%" stopColor="#12151C" />
        </radialGradient>
        <linearGradient id="fx-silver" x1="16" y1="16" x2="48" y2="48" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#EFF6FF" />
          <stop offset="100%" stopColor="#94A8C4" />
        </linearGradient>
        <linearGradient id="fx-beam" x1="16" y1="48" x2="48" y2="16" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#1A9CEB" />
          <stop offset="100%" stopColor="#94E8FF" />
        </linearGradient>
      </defs>
      <rect x="2" y="2" width="60" height="60" rx="15" fill="url(#fx-bg)" stroke="#3B5068" strokeWidth="1.6" />
      <circle cx="32" cy="32" r="20" stroke="#38BDF8" strokeOpacity="0.16" strokeWidth="1.2" />
      <path d="M18 18L46 46" stroke="url(#fx-silver)" strokeWidth="8.5" strokeLinecap="round" />
      <path d="M18 46L46 18" stroke="#101319" strokeWidth="11.5" strokeLinecap="round" strokeOpacity="0.45" />
      <path d="M18 46L46 18" stroke="url(#fx-beam)" strokeWidth="8.5" strokeLinecap="round" />
      <circle cx="32" cy="32" r="2.6" fill="#F0F9FF" />
    </svg>
  );
}
