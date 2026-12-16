import type { ComputedValue } from "./computed-value";
import {
  type Evaluation,
  type IndeterminateReason,
  definite,
  indeterminate,
} from "./evaluation";
import type { EvaluationBudget } from "./evaluator-budget";
import { compareValues } from "./evaluator-operations";
import type { FunctionRegistry } from "./functions";
import type { JsonValue } from "./json-value";
import { type Task, all, wait } from "./evaluator-effect";
import type { EvaluationContext, EvaluatorResolvers } from "./resolvers";
import type { ComparisonOperator, ExpressionNode, PredicateNode } from "./tree";

/** `resolveParticipatingItems`'s own view of `evaluatePredicateInternal` -- the exact signature that function has in evaluator.ts, injected here rather than imported directly so this module has no dependency back on evaluator.ts. Evaluating a `filter` genuinely does need the full recursive predicate evaluator (a filter can itself be arbitrarily nested), but taking it as a parameter rather than an import means this collection-resolution logic and evaluator.ts's mutually-recursive `evaluatePredicateInternal`/`evaluateValueInternal` pair never import each other, so there is no circular-import hazard between the two files. */
export type EvaluatePredicate = (
  node: PredicateNode,
  context: EvaluationContext,
  resolvers: Readonly<EvaluatorResolvers>,
  accumulator: ComputedValue | undefined,
  functions: Readonly<FunctionRegistry>,
  visitedTreeKeys: ReadonlySet<string>,
  treeReferenceDepth: number,
  budget: Readonly<EvaluationBudget>,
  nestingDepth: number,
) => Task<Evaluation<boolean>>;

/** `evaluateFold`'s own view of `evaluateValueInternal`, injected alongside `EvaluatePredicate` to avoid any circular dependency on evaluator.ts. */
export type EvaluateValue = (
  node: ExpressionNode,
  context: EvaluationContext,
  resolvers: Readonly<EvaluatorResolvers>,
  accumulator: ComputedValue | undefined,
  functions: Readonly<FunctionRegistry>,
  visitedTreeKeys: ReadonlySet<string>,
  treeReferenceDepth: number,
  budget: Readonly<EvaluationBudget>,
  nestingDepth: number,
) => Task<Evaluation<ComputedValue>>;

/** A collection candidate paired with its own pre-filter outcome: `"include"`/`"exclude"` when `filter` resolved definitely, or the filter's own indeterminate `Evaluation` when it did not (there is no third, definite-but-neither branch -- see `resolveParticipatingItems` below). */
export interface ResolvedCollectionItem {
  readonly item: unknown;
  readonly filterOutcome: "include" | "exclude" | Evaluation<never>;
}

/**
 * Collection resolution shared by the quantifiers (`some`/`every`) and by `fold` in evaluator.ts: resolves the opaque `collection` reference to its concrete candidate list via `resolvers.resolveCollection`, then evaluates each candidate's optional `filter` (via the injected `evaluatePredicate`, see `EvaluatePredicate`'s own doc comment) with that candidate as its own evaluation context and the accumulator reset to `undefined` -- see the README's "Evaluation context" and "Pre-filtering which items participate" sections. Deliberately stops short of deciding how an indeterminate filter combines with the rest of the surrounding node: `some`/`every` fold a filter-indeterminate item in as its own vote via the surrounding OR/AND absorption, while `fold` has no absorbing value at all and goes indeterminate outright on the same condition -- the two callers need genuinely different combination logic over these same per-item outcomes, so this helper only produces the outcomes and leaves combining them to the caller.
 */
export function* resolveParticipatingItems(
  evaluatePredicate: EvaluatePredicate,
  collection: JsonValue,
  filter: PredicateNode | undefined,
  context: EvaluationContext,
  resolvers: Readonly<EvaluatorResolvers>,
  functions: Readonly<FunctionRegistry>,
  visitedTreeKeys: ReadonlySet<string>,
  treeReferenceDepth: number,
  budget: Readonly<EvaluationBudget>,
  nestingDepth: number,
): Task<ResolvedCollectionItem[]> {
  const candidates: unknown[] = yield* wait(
    resolvers.resolveCollection(collection, context),
  );

  return yield* all(
    candidates.map(function* (item): Task<ResolvedCollectionItem> {
      if (filter === undefined) return { item, filterOutcome: "include" };
      const filterResult = yield* evaluatePredicate(
        filter,
        item,
        resolvers,
        undefined,
        functions,
        visitedTreeKeys,
        treeReferenceDepth,
        budget,
        nestingDepth + 1,
      );
      if (filterResult.status === "indeterminate") {
        return { item, filterOutcome: filterResult };
      }

      return {
        item,
        filterOutcome: filterResult.value ? "include" : "exclude",
      };
    }),
  );
}

/** The first participating item (in declared collection order) whose `filter` evaluation was itself indeterminate, or `undefined` if every participating item's filter resolved definitely -- a filter-excluded item's own `"exclude"` outcome never counts here. Used only by `fold`, which -- unlike `some`/`every`'s OR/AND absorption -- has no absorbing value at all: any participating item's indeterminate filter makes the whole fold indeterminate outright, with no other item's outcome able to override it. */
export function firstFilterIndeterminate(
  participating: readonly ResolvedCollectionItem[],
): IndeterminateReason | undefined {
  for (const { filterOutcome } of participating) {
    if (filterOutcome === "include" || filterOutcome === "exclude") continue;
    if (filterOutcome.status === "indeterminate") return filterOutcome.reason;
  }

  return undefined;
}

/** Evaluates a `fold` expression node (`reduce`, `max`, `min`) using the injected recursive predicate and value evaluators. */
export function* evaluateFold(
  evaluatePredicate: EvaluatePredicate,
  evaluateValue: EvaluateValue,
  node: Readonly<Extract<ExpressionNode, { kind: "fold" }>>,
  context: EvaluationContext,
  resolvers: Readonly<EvaluatorResolvers>,
  functions: Readonly<FunctionRegistry>,
  visitedTreeKeys: ReadonlySet<string>,
  treeReferenceDepth: number,
  budget: Readonly<EvaluationBudget>,
  nestingDepth: number,
): Task<Evaluation<ComputedValue>> {
  const participating = yield* resolveParticipatingItems(
    evaluatePredicate,
    node.collection,
    node.filter,
    context,
    resolvers,
    functions,
    visitedTreeKeys,
    treeReferenceDepth,
    budget,
    nestingDepth + 1,
  );
  const filterIndeterminateReason = firstFilterIndeterminate(participating);
  if (filterIndeterminateReason !== undefined) {
    return { status: "indeterminate", reason: filterIndeterminateReason };
  }
  const includedItems = participating
    .filter(({ filterOutcome }) => filterOutcome === "include")
    .map(({ item }) => item);

  if (node.combiner.mode === "reduce") {
    const initialResult = yield* evaluateValue(
      node.combiner.initial,
      context,
      resolvers,
      undefined,
      functions,
      visitedTreeKeys,
      treeReferenceDepth,
      budget,
      nestingDepth + 1,
    );
    if (initialResult.status === "indeterminate") return initialResult;
    let runningAccumulator = initialResult.value;
    for (const item of includedItems) {
      const stepResult = yield* evaluateValue(
        node.combiner.combine,
        item,
        resolvers,
        runningAccumulator,
        functions,
        visitedTreeKeys,
        treeReferenceDepth,
        budget,
        nestingDepth + 1,
      );
      if (stepResult.status === "indeterminate") return stepResult;
      runningAccumulator = stepResult.value;
    }

    return definite(runningAccumulator);
  }

  if (includedItems.length === 0) {
    return indeterminate(
      "domain-error",
      `'${node.combiner.mode}' has no participating items to seed a running result from`,
    );
  }
  const dominatesOp: ComparisonOperator =
    node.combiner.mode === "max" ? "gt" : "lt";
  let runningExtremum: ComputedValue | undefined;
  for (const item of includedItems) {
    const itemResult = yield* evaluateValue(
      node.combiner.item,
      item,
      resolvers,
      undefined,
      functions,
      visitedTreeKeys,
      treeReferenceDepth,
      budget,
      nestingDepth + 1,
    );
    if (itemResult.status === "indeterminate") return itemResult;
    if (runningExtremum === undefined) {
      runningExtremum = itemResult.value;
      continue;
    }
    const comparison = compareValues(
      dominatesOp,
      itemResult.value,
      runningExtremum,
    );
    if (comparison.status === "indeterminate") return comparison;
    if (comparison.value) runningExtremum = itemResult.value;
  }
  if (runningExtremum === undefined) {
    throw new Error(
      "unreachable: max/min over a non-empty participating list produced no running result",
    );
  }

  return definite(runningExtremum);
}
