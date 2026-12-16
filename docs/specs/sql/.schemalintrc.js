// Naming and design rules for the schema. Explained in ../nombres.md.
module.exports = {
  connection: {
    host: "127.0.0.1",
    port: Number(process.env.PORT_CHECK),
    user: "postgres",
    password: process.env.PGPASSWORD_CHECK,
    database: "postgres",
  },
  plugins: ["./naming-rules.js"],
  rules: {
    "name-casing": ["error", "snake"],
    "name-inflection": ["error", "plural"],
    "prefer-identity-to-serial": ["error"],
    "prefer-jsonb-to-json": ["error"],
    "prefer-text-to-varchar": ["error"],
    "prefer-timestamptz-to-timestamp": ["error"],
    "require-primary-key": ["error"],
    "index-referencing-column": ["error"],
    "no-abbreviations": ["error"],
    "affixes-by-type": ["error"],
  },
  schemas: [{ name: "public" }],
};
