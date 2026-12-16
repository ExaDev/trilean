import type { ComputedValue } from "./computed-value";
import {
  type Evaluation,
  definite,
  firstIndeterminate,
  indeterminate,
} from "./evaluation";
import {
  type EvaluationBudget,
  MAX_TREE_REFERENCE_DEPTH,
  isResourceExhaustion,
  resourceExhausted,
} from "./evaluator-budget";
import {
  evaluateFold,
  resolveParticipatingItems,
} from "./evaluator-collection";
import {
  absenceEvaluation,
  applyArithmetic,
  applyNegate,
  checkReferenceUnit,
  combineAnd,
  combineOr,
  compareText,
  compareValues,
  computeMembershipMatch,
} from "./evaluator-operations";
import { invokeRegisteredFunction } from "./evaluator-functions";
import { literalValue } from "./evaluator-literals";
import type { FunctionRegistry } from "./functions";
import { readAs } from "./read-as";
import { type Task, all, wait } from "./evaluator-effect";
import type { EvaluationContext, EvaluatorResolvers } from "./resolvers";
import {
  type ExpressionNode,
  type PredicateNode,
  ExpressionNodeSchema,
  PredicateNodeSchema,
} from "./tree";

/**
 * `evaluatePredicateInternal` and `evaluateValueInternal` below are co-located in this one file, rather than split across `predicate-evaluator.ts`/`value-evaluator.ts`, because they are mutually recursive: a predicate leaf (`compare`, `textCompare`, `memberOf`, `exists`) holds `ExpressionNode` operands, and an expression node (`conditional`'s `when`, a fold's `filter`) holds `PredicateNode` operands. Splitting them across modules would make each half import the other, and whichever module finished loading second would see the other's export as `undefined` at its own module-evaluation time -- a genuine circular-import TDZ hazard, not merely a style preference. `resolveParticipatingItems` (in `evaluator-collection.ts`) would share that same hazard if it imported `evaluatePredicateInternal` directly, since it calls back into it to evaluate each candidate's filter -- so it instead takes the evaluator as an injected `EvaluatePredicate` parameter (see that type's own doc comment), which is what lets it live in its own file with no circular dependency on this one. The pure, non-recursive value-combination logic (`combineAnd`/`compareValues`/`applyArithmetic` and their siblings) carries no such constraint either and lives in `evaluator-operations.ts`; the resource-limit infrastructure (`EvaluationBudget` and its constants), likewise self-contained, lives in `evaluator-budget.ts`.
 */

export function* evaluatePredicateInternal(
  node: PredicateNode,
  context: EvaluationContext,
  resolvers: Readonly<EvaluatorResolvers>,
  accumulator: ComputedValue | undefined,
  functions: Readonly<FunctionRegistry>,
  visitedTreeKeys: ReadonlySet<string>,
  treeReferenceDepth: number,
  budget: Readonly<EvaluationBudget>,
  nestingDepth: number,
  currentItem?: ComputedValue,
): Task<Evaluation<boolean>> {
  const budgetExceeded = budget.checkNode(nestingDepth);
  if (budgetExceeded !== undefined) return budgetExceeded;
  switch (node.kind) {
    case "not": {
      const operand = yield* evaluatePredicateInternal(
        node.operand,
        context,
        resolvers,
        accumulator,
        functions,
        visitedTreeKeys,
        treeReferenceDepth,
        budget,
        nestingDepth + 1,
        currentItem,
      );
      if (operand.status === "indeterminate") return operand;

      return definite(!operand.value);
    }
    case "and": {
      const [left, right] = yield* all([
        evaluatePredicateInternal(
          node.left,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        ),
        evaluatePredicateInternal(
          node.right,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        ),
      ]);

      return combineAnd(left, right);
    }
    case "or": {
      const [left, right] = yield* all([
        evaluatePredicateInternal(
          node.left,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        ),
        evaluatePredicateInternal(
          node.right,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        ),
      ]);

      return combineOr(left, right);
    }
    case "allOf": {
      const operandResults = yield* all(
        node.operands.map((operand) =>
          evaluatePredicateInternal(
            operand,
            context,
            resolvers,
            accumulator,
            functions,
            visitedTreeKeys,
            treeReferenceDepth,
            budget,
            nestingDepth + 1,
            currentItem,
          ),
        ),
      );

      return operandResults.reduce<Evaluation<boolean>>(
        combineAnd,
        definite(true),
      );
    }
    case "anyOf": {
      const operandResults = yield* all(
        node.operands.map((operand) =>
          evaluatePredicateInternal(
            operand,
            context,
            resolvers,
            accumulator,
            functions,
            visitedTreeKeys,
            treeReferenceDepth,
            budget,
            nestingDepth + 1,
            currentItem,
          ),
        ),
      );

      return operandResults.reduce<Evaluation<boolean>>(
        combineOr,
        definite(false),
      );
    }
    case "compare": {
      const [left, right] = yield* all([
        evaluateValueInternal(
          node.left,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        ),
        evaluateValueInternal(
          node.right,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        ),
      ]);
      if (left.status === "indeterminate") return left;
      if (right.status === "indeterminate") return right;

      return compareValues(node.op, left.value, right.value);
    }
    case "textCompare": {
      const [left, right] = yield* all([
        evaluateValueInternal(
          node.left,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        ),
        evaluateValueInternal(
          node.right,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        ),
      ]);
      if (left.status === "indeterminate") return left;
      if (right.status === "indeterminate") return right;

      return compareText(node.op, left.value, right.value);
    }
    case "memberOf": {
      const operandResult = yield* evaluateValueInternal(
        node.operand,
        context,
        resolvers,
        accumulator,
        functions,
        visitedTreeKeys,
        treeReferenceDepth,
        budget,
        nestingDepth + 1,
        currentItem,
      );
      if (operandResult.status === "indeterminate") return operandResult;

      // Every candidate is evaluated concurrently; the scan below then walks the resolved outcomes in declared order, so a definite match short-circuits the *result* without ever needing to short-circuit the resolver calls themselves.
      const candidateOutcomes = yield* all(
        node.candidates.map(function* (candidate): Task<Evaluation<boolean>> {
          const candidateResult = yield* evaluateValueInternal(
            candidate,
            context,
            resolvers,
            accumulator,
            functions,
            visitedTreeKeys,
            treeReferenceDepth,
            budget,
            nestingDepth + 1,
            currentItem,
          );
          if (candidateResult.status === "indeterminate") {
            return candidateResult;
          }

          return computeMembershipMatch(
            operandResult.value,
            candidateResult.value,
          );
        }),
      );

      for (const outcome of candidateOutcomes) {
        if (outcome.status === "definite" && outcome.value) {
          return definite(node.op === "in");
        }
      }
      // No definite match: indeterminate (first candidate's reason, per the tie-break rule) if any candidate was itself indeterminate or of an incompatible kind/unit; otherwise every candidate was a definite non-match. An empty `candidates` array falls straight through to this same definite non-match result, with no separate empty-list branch needed.
      const reason = firstIndeterminate(...candidateOutcomes);
      if (reason !== undefined) return { status: "indeterminate", reason };

      return definite(node.op === "notIn");
    }
    case "exists": {
      const operandResult = yield* evaluateValueInternal(
        node.operand,
        context,
        resolvers,
        accumulator,
        functions,
        visitedTreeKeys,
        treeReferenceDepth,
        budget,
        nestingDepth + 1,
        currentItem,
      );
      // The data point resolved to *something* unless it was flatly not-found; a resolved-but-unusable value (wrong-type/domain-error) still counts as existing. A not-yet-known operand is neither: answering either way would turn a value that may still arrive into a definite answer that a later evaluation could contradict, so the question stays open and `exists` is indeterminate with that same reason. This is also what keeps `coalesce` from falling through to its next candidate before the earlier one is known. An exhausted resource limit is likewise no statement about the data point: the operand was not evaluated to its end, so the limit's own indeterminate result propagates.
      if (operandResult.status === "indeterminate") {
        if (
          operandResult.reason.code === "not-yet-known" ||
          isResourceExhaustion(operandResult.reason)
        ) {
          return operandResult;
        }
        if (operandResult.reason.code === "not-found") {
          return definite(false);
        }
      }

      return definite(true);
    }
    case "some":
    case "every": {
      const participating = yield* resolveParticipatingItems(
        evaluatePredicateInternal,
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
      // A filter-excluded item contributes no vote at all (as if never in the collection); a filter-indeterminate item contributes its own indeterminate vote, letting a different item's clean match still absorb it -- contrast with `fold`, which has no absorbing value and goes indeterminate outright on the same condition.
      const votes = (yield* all(
        participating.map(function* ({
          item,
          filterOutcome,
        }): Task<Evaluation<boolean> | undefined> {
          if (filterOutcome === "exclude") return undefined;
          if (filterOutcome !== "include") return filterOutcome;

          return yield* evaluatePredicateInternal(
            node.item,
            item,
            resolvers,
            undefined,
            functions,
            visitedTreeKeys,
            treeReferenceDepth,
            budget,
            nestingDepth + 1,
            undefined,
          );
        }),
      )).filter((vote): vote is Evaluation<boolean> => vote !== undefined);
      // `some` is an OR fold seeded at `false`; `every` an AND fold seeded at `true` -- exactly `anyOf`/`allOf`'s own pairwise fold, so an empty `votes` list (an empty collection, or every candidate filtered out) already reduces to `anyOf([])`/`allOf([])`'s own identity values with no separate empty-collection branch.
      const combine = node.kind === "some" ? combineOr : combineAnd;
      const identity = node.kind === "some" ? definite(false) : definite(true);

      return votes.reduce<Evaluation<boolean>>(combine, identity);
    }
    case "anyMatch":
    case "allMatch": {
      const listResult = yield* evaluateValueInternal(
        node.operand,
        context,
        resolvers,
        accumulator,
        functions,
        visitedTreeKeys,
        treeReferenceDepth,
        budget,
        nestingDepth + 1,
        currentItem,
      );
      if (listResult.status === "indeterminate") return listResult;
      if (listResult.value.kind !== "list") {
        return indeterminate(
          "wrong-type",
          `'${node.kind}' requires a 'list' operand; got '${listResult.value.kind}'`,
        );
      }
      const isAny = node.kind === "anyMatch";
      const votes = yield* all(
        listResult.value.items.map((element) =>
          evaluatePredicateInternal(
            node.item,
            context,
            resolvers,
            undefined,
            functions,
            visitedTreeKeys,
            treeReferenceDepth,
            budget,
            nestingDepth + 1,
            element,
          ),
        ),
      );
      const combine = isAny ? combineOr : combineAnd;
      const identity = isAny ? definite(false) : definite(true);

      return votes.reduce<Evaluation<boolean>>(combine, identity);
    }
    case "treeReference": {
      if (resolvers.resolveTree === undefined) {
        return indeterminate(
          "wrong-type",
          "no tree resolver registered for treeReference nodes",
        );
      }
      const keyString = JSON.stringify(node.key);
      if (visitedTreeKeys.has(keyString)) {
        return indeterminate("domain-error", "circular treeReference detected");
      }
      if (treeReferenceDepth >= MAX_TREE_REFERENCE_DEPTH) {
        return resourceExhausted(
          `treeReference chain exceeds the maximum depth of ${MAX_TREE_REFERENCE_DEPTH.toString()}`,
        );
      }
      const resolution = yield* wait(resolvers.resolveTree(node.key, context));
      if (!resolution.found) {
        return absenceEvaluation(
          resolution,
          "treeReference key did not resolve to a tree",
          "the tree for the treeReference key is not yet known",
        );
      }
      const parsed = readAs(PredicateNodeSchema, resolution.node);
      if (!parsed.success) {
        return indeterminate(
          "wrong-type",
          "the referenced tree is not a valid PredicateNode",
        );
      }

      return yield* evaluatePredicateInternal(
        parsed.data,
        context,
        resolvers,
        accumulator,
        functions,
        new Set([...visitedTreeKeys, keyString]),
        treeReferenceDepth + 1,
        budget,
        nestingDepth + 1,
        currentItem,
      );
    }
    default:
      throw new Error("unreachable predicate node kind");
  }
}

export function* evaluateValueInternal(
  node: ExpressionNode,
  context: EvaluationContext,
  resolvers: Readonly<EvaluatorResolvers>,
  accumulator: ComputedValue | undefined,
  functions: Readonly<FunctionRegistry>,
  visitedTreeKeys: ReadonlySet<string>,
  treeReferenceDepth: number,
  budget: Readonly<EvaluationBudget>,
  nestingDepth: number,
  currentItem?: ComputedValue,
): Task<Evaluation<ComputedValue>> {
  const budgetExceeded = budget.checkNode(nestingDepth);
  if (budgetExceeded !== undefined) return budgetExceeded;
  switch (node.kind) {
    case "reference": {
      const resolution = yield* wait(resolvers.resolveValue(node.key, context));
      if (!resolution.found) {
        return absenceEvaluation(
          resolution,
          `no value found for reference key ${JSON.stringify(node.key)}`,
          `the value for reference key ${JSON.stringify(node.key)} is not yet known`,
        );
      }
      const unitError = checkReferenceUnit(node.unit, resolution.value);
      if (unitError !== undefined) return unitError;

      return definite(resolution.value);
    }
    case "accumulator": {
      if (accumulator === undefined) {
        return indeterminate(
          "wrong-type",
          "accumulator used outside a reduce fold's combine expression",
        );
      }

      return definite(accumulator);
    }
    case "item": {
      if (currentItem === undefined) {
        return indeterminate(
          "wrong-type",
          "item used outside an anyMatch or allMatch predicate",
        );
      }

      return definite(currentItem);
    }
    case "call": {
      const argResults = yield* all(
        node.args.map((arg) =>
          evaluateValueInternal(
            arg,
            context,
            resolvers,
            accumulator,
            functions,
            visitedTreeKeys,
            treeReferenceDepth,
            budget,
            nestingDepth + 1,
            currentItem,
          ),
        ),
      );
      const args: ComputedValue[] = [];
      for (const result of argResults) {
        if (result.status === "indeterminate") return result;
        args.push(result.value);
      }

      return invokeRegisteredFunction(functions, node.fn, args, budget);
    }
    case "numberLiteral":
    case "textLiteral":
    case "booleanLiteral":
    case "instantLiteral":
    case "durationLiteral":
    case "complexLiteral":
      return definite(literalValue(node));
    case "arithmetic": {
      const [left, right] = yield* all([
        evaluateValueInternal(
          node.left,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        ),
        evaluateValueInternal(
          node.right,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        ),
      ]);
      // Unlike `and`/`or` (see `combineAnd`/`combineOr` above), arithmetic has no absorbing value: any indeterminate operand always makes the whole node indeterminate, regardless of what the other operand would have been, tie-broken left before right per the tie-break rule.
      if (left.status === "indeterminate") return left;
      if (right.status === "indeterminate") return right;

      return applyArithmetic(node.op, left.value, right.value);
    }
    case "negate": {
      const operand = yield* evaluateValueInternal(
        node.operand,
        context,
        resolvers,
        accumulator,
        functions,
        visitedTreeKeys,
        treeReferenceDepth,
        budget,
        nestingDepth + 1,
        currentItem,
      );
      if (operand.status === "indeterminate") return operand;

      return applyNegate(operand.value);
    }
    case "lookup": {
      // All keys are evaluated concurrently; any indeterminate key makes the whole lookup indeterminate immediately, with no `resolveLookup` call attempted at all -- see the `lookup` section of README.md.
      const keyResults = yield* all(
        node.keys.map((key) =>
          evaluateValueInternal(
            key,
            context,
            resolvers,
            accumulator,
            functions,
            visitedTreeKeys,
            treeReferenceDepth,
            budget,
            nestingDepth + 1,
            currentItem,
          ),
        ),
      );
      const keyValues: ComputedValue[] = [];
      for (const result of keyResults) {
        if (result.status === "indeterminate") return result;
        keyValues.push(result.value);
      }
      const resolution = yield* wait(
        resolvers.resolveLookup(node.table, keyValues, context),
      );
      if (!resolution.found) {
        return absenceEvaluation(
          resolution,
          `no match found in lookup table ${JSON.stringify(node.table)}`,
          `the match in lookup table ${JSON.stringify(node.table)} is not yet known`,
        );
      }

      return definite(resolution.value);
    }
    case "conditional": {
      const hitPolicy = node.hitPolicy ?? "first";
      if (hitPolicy === "first") {
        // Strictly sequential, not concurrent: a for...of loop with early return on the first definite match, or the first indeterminate guard, is required behaviour -- evaluation must never skip past an unresolved guard to try a later case that might only look correct because an earlier one couldn't actually be checked (see the `conditional` section of README.md).
        for (const { when, then } of node.cases) {
          const whenResult = yield* evaluatePredicateInternal(
            when,
            context,
            resolvers,
            accumulator,
            functions,
            visitedTreeKeys,
            treeReferenceDepth,
            budget,
            nestingDepth + 1,
            currentItem,
          );
          if (whenResult.status === "indeterminate") return whenResult;
          if (whenResult.value) {
            return yield* evaluateValueInternal(
              then,
              context,
              resolvers,
              accumulator,
              functions,
              visitedTreeKeys,
              treeReferenceDepth,
              budget,
              nestingDepth + 1,
              currentItem,
            );
          }
        }

        return yield* evaluateValueInternal(
          node.fallback,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        );
      }

      // "unique": every case's `when` is evaluated concurrently -- the same concurrency allOf/anyOf/memberOf's own candidates already use, since resolvers are pure functions of their inputs throughout this design. Absorption is then applied in a strict, non-commutative order: two-or-more confirmed matches is itself an absorbing outcome (mirroring memberOf/some/every's "a confirmed outcome cannot be undone by an unrelated element's data problem"), checked BEFORE any indeterminate case is allowed to poison the result -- but, unlike memberOf/some/every, a single confirmed match does NOT by itself absorb a remaining indeterminate case: that unresolved case might yet turn out to be a second match, which "unique" cannot rule out without knowing its real value, so exactly-one-match is only safe to return once every other case is also known, definitely, not to match.
      const evaluatedCases = yield* all(
        node.cases.map(function* ({
          when,
          then,
        }): Task<{ then: ExpressionNode; whenResult: Evaluation<boolean> }> {
          const whenResult = yield* evaluatePredicateInternal(
            when,
            context,
            resolvers,
            accumulator,
            functions,
            visitedTreeKeys,
            treeReferenceDepth,
            budget,
            nestingDepth + 1,
            currentItem,
          );

          return { then, whenResult };
        }),
      );
      const matches = evaluatedCases.filter(
        ({ whenResult }) =>
          whenResult.status === "definite" && whenResult.value,
      );
      if (matches.length >= 2) {
        return indeterminate(
          "domain-error",
          "more than one case matched under the 'unique' hit policy",
        );
      }
      const reason = firstIndeterminate(
        ...evaluatedCases.map(({ whenResult }) => whenResult),
      );
      if (reason !== undefined) return { status: "indeterminate", reason };
      const [match] = matches;
      if (match === undefined) {
        return yield* evaluateValueInternal(
          node.fallback,
          context,
          resolvers,
          accumulator,
          functions,
          visitedTreeKeys,
          treeReferenceDepth,
          budget,
          nestingDepth + 1,
          currentItem,
        );
      }

      return yield* evaluateValueInternal(
        match.then,
        context,
        resolvers,
        accumulator,
        functions,
        visitedTreeKeys,
        treeReferenceDepth,
        budget,
        nestingDepth + 1,
        currentItem,
      );
    }
    case "fold":
      return yield* evaluateFold(
        evaluatePredicateInternal,
        evaluateValueInternal,
        node,
        context,
        resolvers,
        functions,
        visitedTreeKeys,
        treeReferenceDepth,
        budget,
        nestingDepth,
      );
    case "delegate": {
      if (resolvers.resolveDelegate === undefined) {
        return indeterminate(
          "wrong-type",
          `no delegate handler registered for external system '${node.system}'`,
        );
      }
      const resolution = yield* wait(
        resolvers.resolveDelegate(node.system, node.payload, context),
      );
      if (!resolution.found) {
        return absenceEvaluation(
          resolution,
          `delegate handler for external system '${node.system}' reported no value`,
          `the value from the delegate handler for external system '${node.system}' is not yet known`,
        );
      }

      return definite(resolution.value);
    }
    case "treeReference": {
      if (resolvers.resolveTree === undefined) {
        return indeterminate(
          "wrong-type",
          "no tree resolver registered for treeReference nodes",
        );
      }
      const keyString = JSON.stringify(node.key);
      if (visitedTreeKeys.has(keyString)) {
        return indeterminate("domain-error", "circular treeReference detected");
      }
      if (treeReferenceDepth >= MAX_TREE_REFERENCE_DEPTH) {
        return resourceExhausted(
          `treeReference chain exceeds the maximum depth of ${MAX_TREE_REFERENCE_DEPTH.toString()}`,
        );
      }
      const resolution = yield* wait(resolvers.resolveTree(node.key, context));
      if (!resolution.found) {
        return absenceEvaluation(
          resolution,
          "treeReference key did not resolve to a tree",
          "the tree for the treeReference key is not yet known",
        );
      }
      const parsed = readAs(ExpressionNodeSchema, resolution.node);
      if (!parsed.success) {
        return indeterminate(
          "wrong-type",
          "the referenced tree is not a valid ExpressionNode",
        );
      }

      return yield* evaluateValueInternal(
        parsed.data,
        context,
        resolvers,
        accumulator,
        functions,
        new Set([...visitedTreeKeys, keyString]),
        treeReferenceDepth + 1,
        budget,
        nestingDepth + 1,
        currentItem,
      );
    }
    default:
      throw new Error("unreachable expression node kind");
  }
}

// `createEvaluator` (and the bare module-level `evaluatePredicate`/`evaluateValue` it produces for a default, empty function registry) lives in `evaluator-factory.ts`, a thin caller-facing wrapper over `evaluatePredicateInternal`/`evaluateValueInternal` above -- it only ever calls into this module, never the reverse, so keeping it separate carries none of this file's own circular-import constraint.
