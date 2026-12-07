import nextVitals from 'eslint-config-next/core-web-vitals'

const config = [
  ...nextVitals,
  { ignores: ['.next/**', 'node_modules/**', 'public/**', 'next-env.d.ts'] },
  {
    rules: {
      // The site reads the visitor's system, saved wallpaper and shield status
      // after hydration, which needs a state update in a mount effect.
      'react-hooks/set-state-in-effect': 'warn',
    },
  },
]

export default config
