export type { JsonValue } from "./json-value";
export { JsonValueSchema } from "./json-value";

export type { Evaluation, IndeterminateReason } from "./evaluation";
export {
  IndeterminateReasonSchema,
  definite,
  firstIndeterminate,
  indeterminate,
} from "./evaluation";

export type { ComputedValue, DurationUnit, Unit } from "./computed-value";
export {
  ComputedValueSchema,
  DurationUnitSchema,
  UnitSchema,
  combineUnitsForDivide,
  combineUnitsForMultiply,
  unitsEqual,
} from "./computed-value";

export type {
  Absence,
  EvaluationContext,
  Resolution,
  Resolvers,
  SyncResolvers,
  TreeResolution,
} from "./resolvers";

export type { FunctionFailure, FunctionRegistry } from "./functions";
export { emptyFunctionRegistry } from "./functions";
export { builtinFunctions } from "./builtin-functions";

export type { InputItem, InputsParseResult } from "./input-resolvers";
export { createInputResolvers, parseInputs } from "./input-resolvers";

export type {
  DocumentEvaluation,
  EvaluateDocumentOptions,
  TreeKind,
} from "./evaluate-document";
export { evaluateDocument } from "./evaluate-document";

export {
  createEvaluator,
  createSyncEvaluator,
  evaluatePredicate,
  evaluateValue,
} from "./evaluator-factory";
export type { EvaluatorOptions } from "./evaluator-factory";
export type { CompiledPredicate } from "./evaluator-compiled";
export {
  DEFAULT_MAX_EVALUATION_NODES,
  DEFAULT_MAX_NESTING_DEPTH,
  DEFAULT_MAX_VALUE_ENTRIES,
} from "./evaluator-budget";

export {
  and,
  iff,
  implies,
  nand,
  none,
  nor,
  not,
  or,
  xor,
} from "./derived-connectives";
export type { CountOptions } from "./derived-aggregates";
export {
  argmax,
  argmin,
  average,
  count,
  filter,
  map,
  presenceOf,
  sum,
} from "./derived-aggregates";
export { coalesce } from "./derived-values";
export {
  hierarchicalGlobPattern,
  prefixPattern,
  wildcardPattern,
} from "./derived-patterns";
export {
  complexFromPolar,
  complexLiteralFromPolar,
  complexMagnitude,
  complexPhase,
} from "./complex";

export type {
  AccumulatorNode,
  AllMatchNode,
  AllOfNode,
  AndNode,
  AnyMatchNode,
  AnyOfNode,
  ArithmeticNode,
  ArithmeticOperator,
  BooleanLiteralNode,
  CallNode,
  CompareNode,
  ComparisonOperator,
  ComplexLiteralNode,
  ComplexPolarLiteralNode,
  ComplexRectangularLiteralNode,
  ConditionalCase,
  ConditionalNode,
  DelegateNode,
  DurationLiteralNode,
  EveryNode,
  ExistsNode,
  ExpressionNode,
  FoldCombiner,
  FoldNode,
  HitPolicy,
  InstantLiteralNode,
  ItemNode,
  LookupNode,
  MemberOfNode,
  MembershipOperator,
  NegateNode,
  NotNode,
  NumberLiteralNode,
  OrNode,
  PredicateNode,
  ReferenceNode,
  SomeNode,
  TextCompareNode,
  TextComparisonOperator,
  TextLiteralNode,
  TreeReferenceNode,
} from "./tree";
export {
  AccumulatorNodeSchema,
  AllMatchNodeSchema,
  AllOfNodeSchema,
  AndNodeSchema,
  AnyMatchNodeSchema,
  AnyOfNodeSchema,
  ArithmeticNodeSchema,
  ArithmeticOperatorSchema,
  BooleanLiteralNodeSchema,
  CallNodeSchema,
  CompareNodeSchema,
  ComparisonOperatorSchema,
  ComplexLiteralNodeSchema,
  ComplexPolarLiteralNodeSchema,
  ComplexRectangularLiteralNodeSchema,
  ConditionalCaseSchema,
  ConditionalNodeSchema,
  DelegateNodeSchema,
  DurationLiteralNodeSchema,
  EveryNodeSchema,
  ExistsNodeSchema,
  ExpressionNodeSchema,
  FoldCombinerSchema,
  FoldNodeSchema,
  HitPolicySchema,
  InstantLiteralNodeSchema,
  ItemNodeSchema,
  LookupNodeSchema,
  MemberOfNodeSchema,
  MembershipOperatorSchema,
  NegateNodeSchema,
  NotNodeSchema,
  NumberLiteralNodeSchema,
  OrNodeSchema,
  PredicateNodeSchema,
  ReferenceNodeSchema,
  SomeNodeSchema,
  TextCompareNodeSchema,
  TextComparisonOperatorSchema,
  TextLiteralNodeSchema,
  TreeReferenceNodeSchema,
  arithmeticOperators,
  comparisonOperators,
  durationUnits,
  expressionKinds,
  hitPolicies,
  membershipOperators,
  predicateKinds,
  textComparisonOperators,
} from "./tree";
export type {
  JsonSchema,
  StandardSchemaV1,
  TrileanSchema,
} from "../generated/schemas.js";
