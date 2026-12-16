//! Root package names of the SysML v2 and KerML standard libraries. A
//! reference whose first segment is one of these resolves without the
//! library source being present.

/// The root package names.
pub const PACKAGES: &[&str] = &[
    // KerML kernel semantic library
    "Base", "Links", "Occurrences", "Objects", "Performances", "Transfers", "Metaobjects",
    "KerML", "Observation", "SpatialFrames", "FeatureReferencingPerformances", "ControlPerformances",
    "StatePerformances", "TransitionPerformances", "Clocks", "Triggers", "Multiplicities",
    "ScalarValues", "Collections", "ScalarFunctions", "BaseFunctions", "DataFunctions",
    "ControlFunctions", "CollectionFunctions", "IntegerFunctions", "RationalFunctions",
    "RealFunctions", "ComplexFunctions", "NaturalFunctions", "StringFunctions", "BooleanFunctions",
    "VectorValues", "VectorFunctions", "NumericalFunctions", "TrigFunctions", "SequenceFunctions",
    "OccurrenceFunctions",
    // SysML systems library
    "Items", "Parts", "Ports", "Actions", "States", "Calculations", "Constraints", "Requirements",
    "Cases", "AnalysisCases", "VerificationCases", "UseCases", "Views", "Attributes", "Connections",
    "Interfaces", "Allocations", "Flows", "Metadata", "ModelingMetadata", "ParametersOfInterestMetadata",
    "RiskMetadata", "ImageMetadata", "StandardViewDefinitions", "SysML", "SampledFunctions",
    // Domain libraries
    "Quantities", "MeasurementReferences", "ISQ", "ISQBase", "ISQSpaceTime", "ISQMechanics",
    "ISQThermodynamics", "ISQElectromagnetism", "ISQLight", "ISQAcoustics", "ISQChemistryMolecular",
    "ISQAtomicNuclear", "ISQCharacteristicNumbers", "ISQCondensedMatter", "ISQInformation",
    "SI", "SIPrefixes", "USCustomaryUnits", "UnitsAndScales", "Time", "GeometricShapes",
    "Geometry", "ShapeItems", "MeasurementReferenceScales", "QuantityCalculations", "VectorCalculations",
    "CauseAndEffect", "StandardViewDefinitions", "Analysis",
];

/// Whether `root` is a standard library package name.
pub fn is_standard(root: &str) -> bool {
    PACKAGES.contains(&root)
}
