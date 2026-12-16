// Our own rules for schemalint: names are written in full and say what they hold.

// Abbreviations from the MU Online database, and the most common ones in general. Compared word by word: "level" does not clash with "lvl".
const FORBIDDEN = new Set(
  ("memb guid pwd pw sno tel phon appl modi bloc ctl jf zs bs pt banl shiji mr pk gm cw ml dl dk dw mg lv lvl str dex agi vit ene pos dir num nbr cnt qty amt " +
    "idx val tmp flg cfg usr acc acct char chr inv wh itm opt dur exp pts ts dt desc msg src dst").split(" "),
);

function eachColumn(schemaObject, check) {
  for (const table of schemaObject.tables) {
    check(table.name, null, null);
    for (const column of table.columns) check(table.name, column.name, column.expandedType);
  }
}

const noAbbreviations = {
  name: "no-abbreviations",
  docs: { description: "Names are written in full" },
  process({ schemaObject, report }) {
    eachColumn(schemaObject, (table, column) => {
      const name = column ?? table;
      const bad = name.split("_").find((word) => FORBIDDEN.has(word));
      if (bad) {
        report({
          rule: this.name,
          identifier: [schemaObject.name, table, column].filter(Boolean).join("."),
          message: `"${name}" uses the abbreviation "${bad}": write the full word.`,
        });
      }
    });
  },
};

const affixesByType = {
  name: "affixes-by-type",
  docs: { description: "Dates end in _at or _until, and booleans start with is_, has_ or can_" },
  process({ schemaObject, report }) {
    eachColumn(schemaObject, (table, column, type) => {
      const problem =
        (type === "pg_catalog.timestamptz" && !/_(at|until)$/.test(column) && "a date ends in _at or _until") ||
        (type === "pg_catalog.bool" && !/^(is|has|can)_/.test(column) && "a boolean starts with is_, has_ or can_");
      if (problem) report({ rule: this.name, identifier: `${schemaObject.name}.${table}.${column}`, message: `"${column}": ${problem}.` });
    });
  },
};

module.exports = { noAbbreviations, affixesByType };
