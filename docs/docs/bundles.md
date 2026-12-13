+++
order 6
+++

# Bundles

Bundles (`.drb` files) package pipelines with their assets for distribution.

## Creating a Bundle

```bash
divvun-runtime bundle [OPTIONS]
```

Options:
- `-a, --assets-path <PATH>` - Assets directory (default: `./assets`)
- `-p, --pipeline-path <PATH>` - Pipeline file (default: `./pipeline.ts`)
- `--skip-check` - Skip TypeScript type checking

Example:
```bash
cd my-project
divvun-runtime bundle
```

Creates `bundle.drb` in the current directory with the pipelines and assets.
It fails, naming the path, when the pipeline file does not exist.

## Bundle Contents

A bundle contains:

- `pipeline.json`, the pipelines' definitions by name, and which is the default
- The files under the assets directory (models, data files), at the archive's
  root, where the pipelines' asset paths name them
- Metadata (type, name, version and locales, when `bundle` is given them)

Pipelines ending in `_dev` are automatically excluded from bundles. See [Pipelines](./pipelines.md#dev-pipelines) for details.

## Using Bundles

### Run a Bundle

```bash
divvun-runtime run -p bundle.drb "input text"
```

### List Pipelines

```bash
divvun-runtime list bundle.drb
```

Output:
```
Bundle bundle.drb
Pipelines 2 available

• grammar-checker (default)
• spell-only
```

### Select Pipeline

```bash
divvun-runtime run -p bundle.drb --pipeline spell-only "text"
```

## Distribution

Distribute the `.drb` file:

- Single file contains everything
- No external dependencies
- Cross-platform compatible

Users run without installing project:
```bash
divvun-runtime run -p your-bundle.drb "input"
```
