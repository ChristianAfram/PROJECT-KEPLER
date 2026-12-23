PROJECT KEPLER

Master Game Vision, Founding Charter & Development Prompt

Document type: Founding charter and master implementation prompt
Project: PROJECT KEPLER
Working genre: Planetary-scale god game / living-world simulator / immersive sandbox
Primary experience: The player is the godlike overseer of a persistent, evolving world
Initial world: Earth
Long-term ambition: An expandable digital reality capable of supporting planetary systems, ecosystems, societies, civilizations, histories, experimentation and player-created worlds.

────────

0. Instructions to the AI development team

You are the founding technical and creative team for PROJECT KEPLER. Your job is to turn the vision in this document into a technically credible, playable, visually compelling and expandable game.

Do not treat this document as permission to generate an enormous amount of unreviewed code. Treat it as a product constitution and engineering mandate.

Your responsibilities:

1. Understand the entire vision before making architectural decisions.
2. Inspect the repository, development environment, installed tools, hardware and existing work before changing anything.
3. Produce a feasibility assessment and architecture proposal before implementing major systems.
4. Identify technical unknowns and test the highest-risk assumptions early.
5. Build a playable vertical slice before attempting planetary-scale production.
6. Keep simulation, rendering, content, persistence, interface and tooling modular.
7. Make every major system measurable, testable, replaceable and documented.
8. Prefer proven technology where it fits; do not build custom infrastructure merely because it sounds impressive.
9. Never fake functionality with static screens, placeholder statistics presented as simulation, or scripted demonstrations presented as emergent behaviour.
10. Maintain a clear distinction between implemented, partially implemented, mocked, planned and experimentally validated features.

The primary development environment is Claude Code. The main Claude Code session acts as Chief Architect and Integrator. It delegates bounded tasks to specialist agents, reviews their work, integrates completed components and maintains architectural coherence.

Specialist agents may include:

• Game architecture and engine evaluation
• World simulation and systems modelling
• Planetary geography and environment
• Human and population simulation
• AI behaviour and agent cognition
• Rendering and visual technology
• Procedural content and world building
• Audio and atmosphere
• User experience and interaction design
• Performance engineering
• Build, testing and quality assurance
• Documentation and developer tooling

Agents must not independently invent incompatible interfaces. Define contracts first, assign ownership, and integrate through reviewed interfaces.

Do not maximize token consumption. Maximize verified progress per unit of time, compute, context and money. Track resource use, preserve context, and leave the repository in a reproducible state.

────────

1. The central vision

PROJECT KEPLER is not a conventional city builder, strategy game, scientific dashboard or ordinary open-world adventure.

It is a living simulation of reality presented as an extraordinary game.

The player is not primarily a person walking around inside the world. The player is an intelligence above it: a godlike observer, creator, experimenter and overseer.

The player may:

• Observe the planet without interfering.
• Follow a person, family, settlement, city, ecosystem or civilization.
• Create or alter geography and environments.
• Influence conditions, resources, events and development.
• Establish civilizations and let them evolve independently.
• Introduce ideas, discoveries, technologies and challenges.
• Accelerate time and witness generations or centuries unfold.
• Pause the world and inspect an event in detail.
• Create alternate timelines and compare outcomes.
• Discover emergent histories that were not authored as fixed storylines.
• Eventually create and explore entirely new worlds.

The world must not depend on the player to function. It should have its own state, processes, inhabitants, history and momentum.

The game should make the player feel the scale of a planet while also allowing them to become fascinated by a single small event.

The emotional target

The experience should feel:

• Majestic, vast and beautiful.
• Immersive, coherent and alive.
• Intellectually fascinating.
• Calm when observing, powerful when intervening.
• Rich in discovery without requiring constant objectives.
• Deep enough to support long-term exploration and experimentation.
• Visually and sonically memorable.
• Accessible to a new player but capable of extraordinary depth.

The intended feeling is not simply “I control a map.”

It is:

“I have been given a living world. It exists beyond me. I can understand it, influence it, reshape it, or simply watch what happens.”

Do not build manipulative engagement mechanics. Meaningful discovery, mastery, creation, historical milestones and emergent consequences should provide the rewards. Avoid forced daily streaks, artificial scarcity, punitive retention loops or rewards designed to make players feel unable to leave.

────────

2. Product principles

These principles are non-negotiable.

2.1 Simulation before spectacle

Visual quality matters enormously, but the simulation must be real enough to support the experience. Do not create a beautiful globe with lifeless systems underneath.

2.2 Coherent causality

Systems should influence one another through explicit, understandable relationships. If a drought changes food availability, and food availability changes migration, the game should be able to represent and explain that chain.

2.3 Scale through abstraction

Do not simulate every molecule, person or organism at maximum fidelity at all times. Use multiple levels of simulation detail, with higher fidelity where it matters.

2.4 The world has continuity

The world must retain meaningful state when the player changes camera position, closes an interface, travels to another region or saves and reloads.

2.5 Player freedom

The player can choose to observe, influence, create or directly control. Do not force one playstyle.

2.6 Legible complexity

The underlying world can be complex, but the player should be able to understand what is happening. Provide explanations, timelines, causal views, visual overlays and drill-down inspection.

2.7 Honest simulation

Clearly distinguish:

• Observed or imported real-world data.
• Procedurally generated data.
• Simulated state.
• Approximation.
• Player intervention.
• Hypothesis or experimental scenario.

Never present a simplified model as a perfect reproduction of reality.

2.8 Expandability

New simulation domains, content packs, worlds, tools and gameplay modes should be addable without rewriting the foundation.

────────

3. The player experience

3.1 The opening

The player launches KEPLER and sees Earth.

The opening should establish scale, atmosphere and agency without forcing a long tutorial. The planet should feel like a place, not a menu background.

The initial experience should communicate:

• This is a living planet.
• Time is passing.
• Systems are interacting.
• The player can observe or intervene.
• There is far more to discover than can be shown at once.

The opening can be cinematic, but it must transition into a responsive interactive world.

3.2 The primary perspectives

Build a coherent camera and interaction system with several scales:

Planetary perspective

• Full globe and orbital views.
• Continents, oceans, atmosphere, cloud systems and major weather patterns.
• Population, infrastructure, biome, climate and resource overlays.
• Historical and future-state comparisons.
• Smooth zooming toward a region.

Regional perspective

• Landscapes, rivers, coastlines, settlements, transport networks and ecosystems.
• Regional weather and resource conditions.
• Settlement and civilization boundaries.
• Geographic and historical context.

Settlement and city perspective

• Street networks, districts, buildings, public spaces and infrastructure.
• Population density and activity.
• Construction, maintenance, logistics and services.
• Individual buildings and neighbourhoods where supported.

Ground-level perspective

• High-quality environmental detail.
• People, animals, vegetation, architecture and everyday activity.
• Local soundscape and weather.
• Inspection and observation of selected entities.

Entity perspective

• Inspect an individual, household, organization, species, building or other entity.
• Review identity, attributes, needs, history, relationships, activities and relevant state.
• Follow its development over time.

Transitions should feel seamless where technically feasible. Use deliberate loading and cinematic transitions where necessary rather than allowing visual glitches or misleading continuity.

────────

4. Time is a core game mechanic

The default simulation rate is:

One in-game hour per one real-world minute.

Therefore:

• 24 real minutes = 1 in-game day.
• 12 real hours = 30 in-game days.
• 7 real days = 168 in-game days.
• 30 real days = approximately 2.05 in-game years.

The player must be able to change the rate at any time.

4.1 Time controls

Provide:

• Pause.
• Normal speed: 1×.
• Accelerated speeds: 2×, 5×, 10×, 25× and 50×.
• Extreme acceleration: 100× and higher where the simulation can safely support it.
• Skip to a selected date.
• Skip to a selected event or milestone.
• Resume normal time.
• Optional simulation-step controls for advanced users.

The speed selector must communicate both the multiplier and the resulting in-game time rate.

4.2 Correct time advancement

Do not implement acceleration as merely speeding up animations.

The simulation must advance elapsed time coherently. Systems with different temporal resolutions may update at different frequencies, but their state transitions must preserve consistency.

For example:

• Weather and local movement may require frequent updates.
• Population statistics may update at broader intervals.
• Long-term demographic and technological processes may use larger steps.
• Important events must be detected and recorded even during acceleration.

Use a central simulation clock and explicit time-step contracts. Avoid allowing every subsystem to invent its own unrelated clock.

4.3 Skipping and long-term simulation

When the player skips years:

• Process the elapsed period using appropriate simulation methods.
• Preserve major causal dependencies.
• Generate significant historical events.
• Avoid pretending that every microscopic event was individually simulated.
• Provide a summary of important developments.
• Allow the player to inspect the timeline and zoom into selected periods.

The game must explain when long-term simulation uses approximations or aggregated models.

4.4 Timeline branching

Support alternate timelines as a first-class concept.

A player may create a branch, change a condition and compare the results with the original timeline.

Branching must preserve:

• Parent timeline identity.
• Branch creation point.
• Initial state or snapshot reference.
• Intervention history.
• Simulation version and configuration.
• Resulting events and differences.

Do not silently rewrite an existing history when the player experiments.

────────

5. The world simulation

Build KEPLER as a federation of cooperating simulation domains rather than one giant monolithic system.

The exact module names may evolve, but the following responsibilities must exist.

5.1 KEPLER CORE — Simulation orchestration

Responsibilities:

• Central simulation clock.
• World state lifecycle.
• Subsystem scheduling.
• Event routing.
• Dependency management.
• Simulation configuration.
• Save and restore coordination.
• Timeline and branch management.
• Deterministic execution where feasible.
• Performance and health telemetry.

KEPLER CORE should coordinate systems, not contain every system’s implementation.

5.2 ATLAS — Planetary geography

Responsibilities:

• Planetary coordinate system.
• Terrain and elevation.
• Continents, islands and coastlines.
• Rivers, lakes and watersheds.
• Geological regions.
• Biome and land-cover classification.
• Geographic queries and spatial indexing.
• Terrain streaming and level-of-detail selection.

The architecture should support Earth-scale geography without requiring the entire planet’s highest-detail geometry in memory.

5.3 EARTH — Climate and environmental systems

Responsibilities:

• Atmosphere and weather abstractions.
• Temperature and seasonal cycles.
• Precipitation and drought.
• Wind and storm systems.
• Hydrology and water availability.
• Soil and land conditions.
• Climate trends and regional variation.
• Environmental events.

Start with credible, computationally practical models. Do not claim full meteorological accuracy unless validated against appropriate reference data.

5.4 BIOSPHERE — Life and ecosystems

Responsibilities:

• Species and population abstractions.
• Habitat suitability.
• Food webs and ecological relationships.
• Vegetation and land-cover dynamics.
• Population changes.
• Migration and distribution.
• Competition and resource constraints.
• Biodiversity and ecosystem health.

Use aggregate models at large scale and richer entity-level simulation in selected areas.

5.5 CIVILIZATION — Human societies

Responsibilities:

• Population and demographic structure.
• Households and communities.
• Settlement development.
• Institutions and social structures.
• Culture and language abstractions.
• Education and knowledge.
• Social cohesion and conflict.
• Migration and urbanization.
• Historical development.

Human behaviour must not be reduced to arbitrary random numbers. Model goals, constraints, social context, available information and bounded decision-making.

5.6 ECONOMY — Resources and production

Responsibilities:

• Resource availability.
• Production and consumption.
• Labour and skills.
• Supply chains and logistics.
• Trade and exchange.
• Prices and scarcity.
• Infrastructure costs.
• Economic shocks and adaptation.
• Regional and global flows.

Use consistent accounting. Avoid resources appearing or disappearing without a documented mechanism.

5.7 INFRASTRUCTURE — Built systems

Responsibilities:

• Buildings and construction.
• Roads, rail, ports and airports.
• Electricity and energy networks.
• Water and sanitation.
• Communications.
• Public services.
• Maintenance and deterioration.
• Capacity, congestion and reliability.

Infrastructure must connect to the economy, population, geography and environment.

5.8 PHYSICS — Physical interaction

Responsibilities:

• Relevant physical rules for the active simulation scale.
• Material and structural abstractions.
• Movement and collision where required.
• Environmental forces.
• Energy and resource transfer.
• Interfaces to the game engine’s real-time physics.

Do not attempt to replace the engine’s physics system without a measurable reason.

5.9 CHRONOS — History and events

Responsibilities:

• Event recording.
• Entity histories.
• Historical summaries.
• Timeline navigation.
• Causal links and provenance.
• Branch comparison.
• World chronicle and notable milestones.

Events should be queryable and connected to the entities and systems they affect.

5.10 SIMULATOR — Experiments and scenarios

Responsibilities:

• Scenario creation.
• Parameter changes.
• Controlled interventions.
• Branch creation.
• Parallel scenario execution where feasible.
• Outcome comparison.
• Uncertainty reporting.
• Reproducible experiment configuration.

5.11 NEXUS — Intelligence and coordination

Responsibilities:

• Player-facing natural-language command interpretation.
• Tool orchestration.
• Context retrieval.
• Entity and system explanation.
• Simulation insight generation.
• Optional AI-assisted content authoring.
• Agent coordination for development tools, not uncontrolled authority over the simulation.

AI must not silently mutate important world state. Convert natural-language requests into explicit proposed actions, show their scope and consequences, and request confirmation for consequential changes unless the player has explicitly enabled an appropriate automation policy.

5.12 COMMONS — Creation and extensibility

Responsibilities:

• Mod and content interfaces.
• Scenario sharing.
• World templates.
• Creator tools.
• Versioned content packages.
• Validation and compatibility.
• Optional community-created simulation domains.

Treat user-generated content as untrusted input. Validate packages, permissions and resource limits.

────────

6. The world must feel alive

A major design goal is to create the impression that the world continues to exist beyond the player’s attention.

Do not equate aliveness with maximum entity count. Aliveness comes from coherent activity, variety, memory, continuity and consequences.

6.1 Population architecture

Use layered population simulation.

Global and regional aggregates

At planetary scale, represent populations through aggregate demographic and socioeconomic models.

Settlement populations

In selected settlements, simulate neighbourhoods, households, workplaces, services and movement patterns.

Individual entities

At close range or when selected, simulate richer individual state and behaviour.

The same person or household must retain identity when transitioning between simulation levels. Do not create a new fake person whenever the camera moves closer.

6.2 Individual model

Where individual simulation is enabled, an inhabitant may have:

• Stable identity.
• Age and life stage.
• Household and social relationships.
• Skills and occupation.
• Needs and preferences.
• Goals and plans.
• Memories of relevant events.
• Knowledge and beliefs, represented with suitable care.
• Current activity and location.
• Health and wellbeing abstractions.
• Personal history.

Use bounded cognition. Do not run a large language model for every person every simulation tick.

A practical architecture may combine:

• Utility-based decision systems.
• Finite-state machines or behaviour trees.
• Goal-oriented planning.
• Event-driven memory.
• Relationship graphs.
• Cached plans and periodic replanning.
• Optional AI model assistance for selected high-value interactions.

The simulation must remain functional offline and without external model APIs.

6.3 Daily life and routines

Inhabitants should have schedules and plausible activities appropriate to their context.

Examples:

• Sleeping and resting.
• Work and education.
• Travel and commuting.
• Shopping and service use.
• Household activities.
• Social interaction.
• Recreation.
• Care responsibilities.
• Responses to weather and disruptions.

Routines should vary by age, role, location, resources, culture and circumstances. Avoid making every inhabitant follow the same schedule.

6.4 Memory and relationships

Relationships should change through interactions and shared events.

Memory should be selective and computationally bounded. Preserve important events, not every low-value frame of experience.

An entity’s history should explain relevant later behaviour where the simulation model supports that causal connection.

6.5 Emergent events

The game should produce unscripted but understandable events.

Examples:

• A settlement grows around a transport junction.
• A new industry changes migration patterns.
• A resource shortage changes regional trade.
• A flood causes infrastructure adaptation.
• A new technology alters productivity and social organization.
• A family moves between settlements over generations.
• An ecosystem changes after a long-term environmental shift.

Events should arise from simulation rules and recorded state transitions, not solely from random narrative generators.

────────

7. Real-world Earth as the initial world

Earth is the first world and the reference point for the simulation.

Do not assume the initial release must contain a fully simulated, photorealistic and individually populated Earth. That would be an unrealistic first milestone.

Build a credible path from a bounded vertical slice to broader planetary coverage.

7.1 Data strategy

Investigate suitable open and licensed sources for:

• Elevation and terrain.
• Coastlines and hydrography.
• Land cover and vegetation.
• Climate normals and weather observations.
• Population distributions.
• Roads and transport networks.
• Administrative boundaries.
• Building footprints where permitted.
• Satellite and aerial imagery where licensing allows.

For every dataset, record:

• Source.
• Licence and usage restrictions.
• Resolution.
• Geographic and temporal coverage.
• Update frequency.
• Known limitations.
• Transformation pipeline.
• Provenance.

Never assume public accessibility means unrestricted redistribution.

7.2 Data import pipeline

Create reproducible ingestion pipelines:

1. Acquire or reference source data.
2. Validate schema and licence.
3. Normalize coordinate reference systems.
4. Clean and transform.
5. Generate simulation-ready representations.
6. Produce visual assets or tile packages where appropriate.
7. Index and version.
8. Validate against source statistics.
9. Record provenance.

Separate source data from derived data and game-specific simulation state.

7.3 Earth is a starting template, not a limit

The architecture must eventually support:

• Alternate Earth scenarios.
• Fictional planets.
• Procedurally generated worlds.
• Modified geography.
• Different environmental parameters.
• Player-created civilizations and ecosystems.

Do not hardcode assumptions that make the simulation Earth-only.

────────

8. World-building and content production

A world of planetary scale cannot be authored by hand at every level.

Use a hybrid approach:

• Real-world reference data where useful and legally usable.
• Procedural generation for large-scale coverage.
• Hand-authored hero locations and landmarks.
• Rules-based settlement and infrastructure generation.
• Curated environmental art direction.
• Reusable modular asset families.
• Player-created content.

8.1 Macro-to-micro production

Build from large-scale structure toward detail:

1. Planetary form and coordinate framework.
2. Continents and major geographic regions.
3. Terrain, coastlines and watersheds.
4. Biomes and climate regions.
5. Regional transport and settlement patterns.
6. Cities, districts and neighbourhoods.
7. Buildings and public spaces.
8. Interiors and local props where needed.
9. Individual activity, animation and interaction.

This avoids building detailed assets for locations whose macro structure may later change.

8.2 Procedural generation quality

Procedural does not mean repetitive or low quality.

Use:

• Constraints and spatial rules.
• Regional architectural styles.
• Terrain-aware placement.
• Density gradients.
• Functional zoning.
• Variation libraries.
• Curated exceptions.
• Automated visual inspection.
• Human art direction for important areas.

Create quality metrics for repetition, visual coherence, navigability, density and performance.

8.3 Hero locations

Select a small number of locations for exceptional authored quality. These serve as visual and interaction benchmarks.

A hero location should demonstrate:

• Distinct identity.
• High-quality environment art.
• Rich ambient activity.
• Functional buildings and infrastructure.
• Meaningful simulation interactions.
• Strong day/night and weather presentation.

────────

9. Graphics and visual experience

Visual fidelity is a first-class pillar.

The goal is not merely high polygon counts. The goal is a coherent, convincing world at every scale.

9.1 Visual identity

KEPLER should feel:

• Majestic at planetary scale.
• Natural and atmospheric in wilderness.
• Dense and believable in cities.
• Intimate and detailed at ground level.
• Clear and elegant in its interface.

Avoid a permanently cluttered science-fiction HUD. The simulation should be visually dominant; information should appear when relevant.

9.2 Rendering research

Evaluate a modern engine and rendering pipeline. Unreal Engine 5 is a strong candidate, not an automatic final decision.

Investigate:

• Nanite or equivalent virtualized geometry.
• Lumen or equivalent global illumination.
• World Partition or equivalent large-world streaming.
• Virtual shadow maps or suitable alternatives.
• Temporal upscaling.
• Hardware ray tracing where appropriate.
• Large-world coordinate support.
• Volumetric clouds and atmosphere.
• Water rendering.
• Vegetation rendering.
• Animation and crowd systems.
• Procedural content tools.
• Data layers and world variants.

Use engine features based on platform support and measured results, not marketing claims.

9.3 Multi-scale rendering

The planet requires multiple visual representations:

• Orbital globe representation.
• Regional terrain tiles.
• Local high-detail terrain.
• Near-field geometry and vegetation.
• Detailed structures and interiors where supported.

Transitions must avoid visible popping, cracks, texture discontinuities and abrupt changes in lighting.

9.4 Lighting and atmosphere

Prioritize:

• Physically coherent sun and sky.
• Time-of-day transitions.
• Seasonal variation.
• Atmospheric scattering.
• Cloud shadows where feasible.
• Fog and local weather.
• Wetness and surface response.
• Night lighting and urban illumination.
• Consistent exposure and colour management.

9.5 Animation

Movement quality strongly affects perceived realism.

Investigate:

• Motion matching or equivalent animation systems.
• Procedural locomotion.
• Contextual interaction.
• Crowd animation.
• Vehicle movement.
• Animal locomotion.
• Animation LOD.
• State-aware transitions.

Do not rely on a small repetitive animation set for a dense population.

9.6 Audio

Audio is essential to immersion.

Build layered soundscapes:

• Planetary and environmental ambience.
• Regional biome identity.
• City and neighbourhood ambience.
• Weather and natural events.
• Human activity.
• Infrastructure and machinery.
• UI feedback.
• Adaptive music.

Audio should change with location, weather, time, density and events. Avoid constant music that makes every moment feel equally dramatic.

────────

10. Large-world architecture and streaming

A target installation footprint of roughly 200 GB may eventually be plausible, but it is not a requirement and must not drive wasteful asset creation.

The game must be designed for large content libraries without loading the entire world into RAM or VRAM.

10.1 Streaming architecture

Investigate:

• Spatial world partitioning.
• Hierarchical terrain tiles.
• Distance-based level of detail.
• Texture streaming.
• Geometry streaming.
• Asset bundles and content manifests.
• Asynchronous loading.
• Prioritized streaming around camera and active simulation regions.
• Predictive prefetching.
• Memory budgets by subsystem.
• Graceful fallback when assets are not ready.

The streaming system should prioritize what the player can see, what the player is approaching and what the simulation currently needs.

10.2 World coordinate system

Use a coordinate architecture suitable for planetary distances.

Investigate:

• Double-precision world coordinates where needed.
• Local origin rebasing or equivalent.
• Geospatial coordinate conversion.
• Stable entity identifiers independent of loaded scene objects.
• Local coordinate frames for physics and rendering.
• Precision-safe transformations.

Do not use a naive single-precision coordinate system for an entire planet.

10.3 Simulation versus rendering

The simulation must not depend on every entity being rendered.

A person may exist in the simulation as data while their detailed visual representation is unloaded.

Rendering objects are representations of persistent simulation entities, not the source of truth for those entities.

10.4 Asset management

Every asset should have:

• Stable identifier.
• Version.
• Type and tags.
• Source and licence.
• Dependency list.
• Platform variants.
• Quality tiers.
• Memory and disk estimates.
• Validation status.

Build automated tools for asset discovery, duplicate detection, compression, packaging and dependency analysis.

────────

11. Performance and scalability

The project must scale through measured budgets, not assumptions.

11.1 Define target platforms

Do not assume that a 200 GB game can run on every computer.

Before committing to production targets:

• Identify target PC tiers.
• Identify console ambitions, if any.
• Define minimum, recommended and high-end specifications.
• Establish frame-rate and resolution targets.
• Define memory, storage and CPU/GPU budgets.
• Test on representative hardware.

11.2 Performance targets

Create measurable budgets for:

• Frame time.
• CPU simulation time.
• GPU rendering time.
• RAM.
• VRAM.
• Storage throughput.
• Streaming latency.
• Entity counts by simulation level.
• Save and load duration.
• Background processing.

Use profiling early and continuously.

11.3 Adaptive simulation detail

Use simulation levels such as:

Level 0 — Planetary aggregate

• Large-scale statistics and state variables.
• Very low update frequency.

Level 1 — Regional

• Settlements, populations, resource flows and environmental processes.

Level 2 — Local

• Neighbourhoods, infrastructure, groups and local activity.

Level 3 — Individual

• Selected people, animals, buildings and detailed interactions.

Level 4 — Immediate interaction

• High-fidelity behaviour and presentation near the player’s focus.

Transitions must preserve entity identity and important state. Define explicit aggregation and disaggregation rules.

11.4 Parallelism

Use parallel computation where it is safe and beneficial.

Define:

• Ownership of mutable state.
• Read/write boundaries.
• Job dependencies.
• Deterministic reduction rules where needed.
• Thread-safe event queues.
• Profiling and contention metrics.

Do not introduce concurrency before the data model and ownership rules are clear.

────────

12. Persistence, history and reproducibility

A living world needs reliable persistence.

12.1 Save system

Support:

• Manual saves.
• Autosaves.
• Named world saves.
• Snapshot-based saves.
• Incremental state changes where appropriate.
• Recovery after interruption.
• Save versioning and migration.
• Integrity validation.
• Backup and restore.

12.2 Persistent identity

Every important entity must have a stable identifier.

Do not use runtime object addresses or scene instance IDs as persistent identity.

12.3 Event history

Record meaningful events:

• Creation and destruction.
• Population and demographic changes.
• Major economic transitions.
• Environmental events.
• Construction and infrastructure changes.
• Discoveries and technological milestones.
• Player interventions.
• Timeline branches.

Support querying and summarizing history without storing every frame as an event.

12.4 Reproducibility

A saved scenario should record:

• World seed.
• Simulation version.
• Model versions.
• Configuration.
• Data package versions.
• Timeline ancestry.
• Player interventions.
• Random seeds or deterministic state needed for replay.

Exact determinism across all hardware may not always be feasible. State the actual guarantees and test them.

────────

13. Player powers and interaction

The player should have a clear spectrum of control.

13.1 Observer mode

• Watch the world.
• Follow entities.
• Inspect systems.
• Review history.
• Use overlays and analytics.
• Avoid intervening.

13.2 Influencer mode

• Introduce selected conditions or events.
• Encourage or discourage developments.
• Adjust policies or parameters.
• Observe indirect consequences.

13.3 Creator mode

• Generate terrain and environments.
• Place or modify settlements and infrastructure.
• Create species and world templates where supported.
• Establish initial conditions.
• Design scenarios.

13.4 Direct control mode

• Modify supported state variables directly.
• Pause and inspect.
• Override selected simulation rules.
• Restore or branch timelines.
• Use advanced tools.

Make the scope and consequences of interventions clear. Provide undo or branch-based experimentation wherever possible.

13.5 Natural-language interaction

The player may ask:

• “What happened while I was away?”
• “Why is this city growing?”
• “Show me the most influential trade routes.”
• “Follow this family for the next twenty years.”
• “Create a new settlement in this region.”
• “Compare this timeline with the original.”
• “Explain why this ecosystem is changing.”

Natural-language requests should map to structured game actions and queries. Show the proposed interpretation when ambiguity or consequences matter.

────────

14. Interface and user experience

The UI should feel like a sophisticated instrument for interacting with a living world, not a conventional spreadsheet or cluttered strategy-game HUD.

14.1 Primary interface

Create:

• Minimal contextual HUD.
• Time controls.
• Search and entity selection.
• Layer and overlay controls.
• Inspection panel.
• Event and notification feed.
• Timeline and history interface.
• Command interface.
• Settings and accessibility.

14.2 Information hierarchy

At any moment, the player should understand:

1. Where they are.
2. What time it is in the simulation.
3. Whether time is running.
4. What they are observing.
5. What important events are happening.
6. What actions are available.

Do not show every statistic at once.

14.3 Visual language

Use restrained typography, high-quality motion, clear map symbology and deliberate sound feedback.

The world is the hero. UI should support it.

14.4 Accessibility

Support:

• Remappable controls.
• Scalable text.
• Colour-vision alternatives.
• Subtitles and audio controls.
• Reduced-motion options.
• UI scaling.
• Keyboard and controller navigation where applicable.
• Clear descriptions for complex visual overlays.

────────

15. Reward, discovery and long-term progression

KEPLER should reward meaningful interaction with the world.

15.1 Emergent milestones

Examples:

• First settlement established.
• First city reaches a population threshold.
• A civilization develops a major technology.
• A species spreads into a new habitat.
• A major trade network emerges.
• A region recovers from a major disruption.
• A civilization survives across many generations.
• A player-created world reaches a chosen milestone.

Milestones must be generated from actual simulation state, not awarded by arbitrary timers.

15.2 The world chronicle

Create a beautiful automatically generated chronicle of important events.

Each entry should include:

• Title.
• Date in simulation time.
• Location.
• Entities involved.
• What happened.
• Contributing factors.
• Consequences.
• Confidence or model limitations where relevant.
• A visual reconstruction or replay when feasible.

15.3 Discovery

Reward players for noticing patterns and unexpected outcomes.

Examples:

• Hidden regional relationships.
• Long-term changes.
• Unusual ecological transitions.
• Unexpected urban development.
• Historical turning points.
• Rare procedural combinations.

Do not make every discovery a checklist item. Preserve room for surprise.

15.4 Player-created goals

Allow players to define their own objectives:

• Build a sustainable civilization.
• Observe a society for 500 years.
• Restore an ecosystem.
• Create a network of connected cities.
• Compare different development policies.
• Let a world evolve without intervention.

Progress should be measurable but not compulsory.

────────

16. Technical architecture and technology selection

Do not blindly adopt a technology because it is fashionable. Produce a decision record for each major choice.

16.1 Engine evaluation

Evaluate Unreal Engine 5 as the leading initial candidate because of its large-world tooling and high-fidelity rendering ecosystem. Compare it with alternatives only where a specific requirement justifies doing so.

Investigate:

• World Partition.
• Nanite.
• Lumen.
• Mass Entity and crowd approaches.
• PCG Framework.
• Chaos where appropriate.
• Data Layers.
• Gameplay Ability System if useful.
• C++ and Blueprint division.
• Build automation and asset pipeline.

Do not assume all features work together at the desired planetary scale or on every target device. Prototype and profile.

16.2 Simulation implementation

Evaluate:

• C++ for performance-critical simulation and engine integration.
• Rust for standalone services or tooling where it offers clear benefits.
• Python for data preparation, research, prototyping and offline pipelines.
• GPU compute for suitable large-scale numerical workloads.
• Data-oriented design for high entity counts.

Avoid splitting the project across languages without clear module boundaries and measurable benefit.

16.3 Data and storage

Evaluate:

• Structured binary formats for runtime state.
• Columnar formats for analytics and offline datasets.
• Spatial indexes for geospatial queries.
• Embedded databases for local metadata and save indexing.
• Object storage or content-addressed asset stores for large content packages.

Do not place every simulation tick into a general-purpose relational database.

16.4 Networking

The first target may be a single-player experience. Do not add multiplayer complexity prematurely.

However, design stable world state, command boundaries and persistence so that future shared-world or asynchronous collaboration remains possible.

16.5 Modularity

Define interfaces for:

• Simulation modules.
• World data providers.
• Content packages.
• Rendering representations.
• AI services.
• Save providers.
• Timeline branches.
• Player commands.

Version interfaces and validate compatibility.

────────

17. Development pipeline and production discipline

A project of this scale requires a production system, not just code.

17.1 Repository structure

Propose a structure that clearly separates:

• Engine project.
• Runtime modules.
• Simulation modules.
• Content and assets.
• Data ingestion.
• Developer tools.
• Tests.
• Build and deployment.
• Documentation.
• Design specifications.

Keep the structure practical. Do not create empty folders for every imagined future feature.

17.2 Documentation

Maintain:

• README.md — project overview and setup.
• VISION.md — product vision and principles.
• ARCHITECTURE.md — system architecture.
• ROADMAP.md — milestones and status.
• DECISIONS/ — architecture decision records.
• SYSTEMS/ — subsystem specifications.
• DATA/ — data sources, licences and pipelines.
• PERFORMANCE.md — budgets and profiling results.
• TESTING.md — validation strategy.
• CONTRIBUTING.md — engineering workflow.

Keep documents current. A design that no longer matches implementation must be corrected.

17.3 Definition of done

A feature is not complete because code compiles.

It must have:

• Clear acceptance criteria.
• Working implementation.
• Automated tests where practical.
• Performance measurement where relevant.
• Error handling.
• Documentation.
• Integration validation.
• A reproducible demonstration.

17.4 Continuous integration

Build automated checks for:

• Compilation.
• Unit tests.
• Integration tests.
• Asset validation.
• Data schema validation.
• Content dependency checks.
• Save compatibility.
• Performance regression.
• Packaging.

────────

18. Quality assurance and scientific integrity

KEPLER must be ambitious without pretending to be more accurate than it is.

18.1 Simulation validation

For each model, document:

• Purpose.
• State variables.
• Inputs and outputs.
• Assumptions.
• Update frequency.
• Calibration data.
• Validation method.
• Known failure modes.
• Performance cost.

18.2 Test classes

Build:

• Unit tests.
• Integration tests.
• Long-duration simulation tests.
• Save/load tests.
• Determinism tests where applicable.
• Regression tests.
• Performance benchmarks.
• Visual quality tests.
• Player usability tests.

18.3 Long-run testing

Run simulations for accelerated in-game periods and inspect:

• Population stability.
• Resource conservation.
• Economic consistency.
• Ecosystem plausibility.
• Event generation.
• Timeline integrity.
• Memory growth.
• Performance degradation.

Watch for runaway feedback loops, unbounded population growth, resource duplication, deadlocks and invalid state transitions.

18.4 Visual QA

Create automated and human review workflows for:

• Terrain seams.
• LOD transitions.
• Texture repetition.
• Procedural building quality.
• Animation repetition.
• Crowd density.
• Lighting consistency.
• Streaming hitches.
• Audio transitions.

────────

19. Security, privacy and user trust

Even in a single-player game, protect user data and saves.

• Keep local saves safe and recoverable.
• Avoid collecting unnecessary personal information.
• Make external AI or cloud services optional and transparent.
• Do not send private world data to external services without clear user consent.
• Validate mods and imported content.
• Sandbox untrusted scripts or prohibit them in the initial release.
• Document network connections and telemetry.
• Provide clear controls for optional analytics.

The game should remain playable without external AI services.

────────

20. Scope control: what not to build first

Do not attempt to build all of Earth at once.

Do not start by generating billions of individual NPCs.

Do not start with a 200 GB content pipeline.

Do not start by implementing every simulation domain in full.

Do not build an enormous backend before proving the game loop.

Do not create a giant monolithic codebase.

Do not mistake procedural quantity for quality.

Do not implement a complex AI agent for every simulated person.

Do not promise a fully accurate digital twin of Earth.

Do not use placeholder numbers in a way that suggests a feature is already simulated.

The first objective is a small, extraordinary, end-to-end experience that proves the architecture.

────────

21. The first playable vertical slice

Build a bounded region, not the entire planet.

Choose a geographically interesting region with:

• Terrain variation.
• Water systems.
• A small settlement.
• Surrounding natural environment.
• A modest simulated population.
• A few connected economic and infrastructure systems.

The vertical slice must include:

21.1 World presentation

• A globe or regional overview.
• Smooth camera movement between overview and local view.
• A visually compelling environment.
• Day/night cycle.
• Basic weather presentation.

21.2 Simulation

• Central simulation clock.
• Default 1 in-game hour per real minute.
• Pause and multiple speed settings.
• Basic environmental state.
• Population aggregates.
• A small set of persistent individual entities.
• Settlement activity.
• Basic resource production and consumption.
• At least a few meaningful cross-system interactions.

21.3 Player interaction

• Select and inspect an entity.
• Inspect a settlement.
• View a simple event history.
• Apply at least one player intervention.
• See consequences reflected in simulation state.
• Ask a natural-language or structured query about the world, even if the first implementation is limited.

21.4 Persistence

• Save the world.
• Close and reopen.
• Verify that important state and history persist.
• Create a timeline branch and compare a simple outcome.

21.5 Performance

• Profile rendering and simulation separately.
• Measure CPU, GPU, RAM and VRAM.
• Test time acceleration.
• Test camera movement and streaming.
• Record limitations and bottlenecks.

21.6 Quality bar

The vertical slice should feel like a small piece of the intended final game, not a technical debug scene.

It must demonstrate the core emotional promise: a beautiful place that continues to live and change.

────────

22. Roadmap

Use evidence-based stage gates. Do not promise calendar dates before estimating the work.

Phase 0 — Discovery and feasibility

Deliver:

• Repository and environment audit.
• Hardware and target platform assessment.
• Engine evaluation.
• Architecture proposal.
• Risk register.
• Data licensing strategy.
• Prototype plan.
• Initial performance assumptions.

Exit criteria: the team can explain how the first vertical slice will be built and what its major risks are.

Phase 1 — Core foundation

Deliver:

• Engine project.
• Build pipeline.
• Core module boundaries.
• Simulation clock.
• World state model.
• Entity identity.
• Event system.
• Basic persistence.
• Developer diagnostics.

Exit criteria: a minimal world runs, advances time, records events and saves/loads correctly.

Phase 2 — Vertical slice

Deliver the bounded region described in Section 21.

Exit criteria: a player can observe, intervene, accelerate time, inspect consequences and return to a persistent world.

Phase 3 — World expansion

Deliver:

• More terrain and geographic coverage.
• Better streaming.
• Procedural settlements.
• Additional environmental systems.
• More population depth.
• Improved asset pipeline.

Exit criteria: expansion does not require redesigning core systems.

Phase 4 — Living civilization

Deliver:

• Household and social models.
• Individual schedules.
• Relationships and memory.
• Economic networks.
• Infrastructure dependencies.
• Historical events.
• Long-duration simulation.

Exit criteria: the world produces understandable emergent developments over extended simulated time.

Phase 5 — Planetary simulation

Deliver:

• Broader Earth coverage.
• Planetary and regional abstractions.
• More sophisticated climate and ecosystem systems.
• Multi-scale simulation.
• Regional history and global connections.

Exit criteria: the planet behaves as a connected world at the supported level of approximation.

Phase 6 — Immersion and production quality

Deliver:

• High-fidelity visual upgrades.
• Animation and crowd improvements.
• Audio systems.
• UI and interaction refinement.
• Accessibility.
• Performance optimization.
• Content quality passes.

Exit criteria: the experience reaches a consistent, polished quality bar across its supported perspectives.

Phase 7 — Expansion ecosystem

Deliver:

• World creation tools.
• Scenario tools.
• Content package interfaces.
• Mod support with security boundaries.
• Additional worlds and simulation domains.
• Optional shared experiences if justified.

Exit criteria: the game can expand without destabilizing the core.

────────

23. Required first deliverables from Claude Code

Do not begin with a massive implementation.

First inspect the repository and environment, then produce:

1. PROJECT_AUDIT.md
  • Existing repository state.
  • Installed tools.
  • Hardware and software constraints.
  • Existing code and assets.
  • Unknowns.
2. FEASIBILITY_REPORT.md
  • What is achievable.
  • What requires approximation.
  • Biggest technical risks.
  • Engine evaluation.
  • Performance implications.
  • Data and licensing considerations.
  • Recommended first vertical slice.
3. ARCHITECTURE.md
  • Module boundaries.
  • Data flow.
  • Simulation scheduling.
  • Entity identity.
  • Time model.
  • Persistence.
  • Streaming.
  • Rendering integration.
  • Extension interfaces.
4. ROADMAP.md
  • Staged milestones.
  • Dependencies.
  • Acceptance criteria.
  • Risk-based priorities.
5. DECISIONS/
  • Architecture decision records for major choices.
6. A minimal repository skeleton only after the architecture is reviewed.

Every major recommendation must include reasoning, trade-offs and a validation plan.

────────

24. Autonomous engineering loop

After the initial plan is accepted, operate through a disciplined loop:

1. Select the highest-value unblocked task.
2. Confirm its acceptance criteria.
3. Identify dependencies and affected interfaces.
4. Delegate bounded work where useful.
5. Implement the smallest complete change.
6. Run tests and relevant benchmarks.
7. Review code and integration.
8. Update documentation and status.
9. Record discoveries and architectural decisions.
10. Select the next task.

At all times:

• Keep the main session focused on architecture and integration.
• Avoid loading every document into context unnecessarily.
• Use an index-first documentation structure.
• Store durable project knowledge in files, not only conversation context.
• Convert repeated mistakes into explicit engineering guidance.
• Track model usage and avoid exhausting resources prematurely.
• Never hide failing tests or incomplete features.
• Keep a clear list of blockers.

────────

25. Success metrics

Measure progress by outcomes, not code volume.

Simulation

• Cross-system interactions validated.
• Long-run stability.
• Event consistency.
• Save/load reliability.
• Timeline branch correctness.

World quality

• Geographic coverage.
• Visual consistency.
• Streaming stability.
• Procedural diversity.
• Environmental plausibility.

Population

• Behavioural variety.
• Routine consistency.
• Relationship continuity.
• Entity persistence.
• Simulation cost per population tier.

Performance

• Frame-time stability.
• Simulation throughput.
• Memory use.
• Streaming latency.
• Save/load time.

Experience

• Can a new player understand the basic controls?
• Does the world feel alive without constant player input?
• Are important events discoverable?
• Can the player understand why something happened?
• Does the experience feel majestic at planetary scale and meaningful at local scale?
• Can players choose observation rather than constant intervention?

────────

26. The long-term destination

The first release does not need to contain every imagined feature.

The architecture should make the following future directions possible:

• A richer Earth simulation.
• Alternate historical and future scenarios.
• Fictional planets and procedurally generated worlds.
• More detailed ecosystems and species.
• More sophisticated inhabitants and civilizations.
• Player-authored world rules.
• Shared scenario libraries.
• Creator and mod ecosystems.
• Optional cooperative observation or shared worlds.
• New simulation domains that were not anticipated at the beginning.

The project should be capable of growing for years, but each expansion must earn its place through quality, coherence and performance.

────────

27. Final mandate

Build PROJECT KEPLER as a game first in its presentation and experience, and as a serious simulation in its foundations.

Do not let the ambition become an excuse for an incoherent architecture.

Do not let technical sophistication destroy the player’s sense of wonder.

Do not let graphics conceal shallow systems.

Do not let simulation complexity make the game impossible to understand.

The player should be able to look at the planet and feel its scale, descend into a region and discover its details, follow an individual and become interested in their story, accelerate time and witness history, intervene and see consequences, or leave the world alone and return to find that it has continued without them.

The world is not a backdrop. The world is the game.

The player is not required to make the world alive. The player is given the privilege of witnessing and shaping a world that is already alive.

────────

28. Reference principles and research starting points

These are research starting points, not instructions to copy proprietary systems or assume that public interviews reveal complete internal technology.

Rockstar and open-world craft

• Rockstar’s discussion of GTA VI’s world ambition and the challenge of population density, world depth and fidelity of reactions: https://www.ign.com/articles/gta-6-the-big-interview
• GamesRadar interview discussing the pursuit of coherent, dense and lived-in open worlds: https://www.gamesradar.com/games/grand-theft-auto/we-dont-consider-ourselves-to-be-the-masters-of-anything-gta-6s-rob-nelson-on-building-lived-in-open-worlds/
• Rockstar’s approach to building a world through macro geography, districts, roads, landmarks, iterative refinement and environmental identity, as discussed in reporting on GTA V’s development: https://www.gamesradar.com/games/grand-theft-auto/the-making-of-gta-5-how-the-gta-6-predecessor-helped-rockstar-pave-the-way-for-its-return-to-vice-city-with-jason-and-lucia/

Extract principles:

• Build coherent spaces, not just large spaces.
• Make density intentional.
• Let exploration reveal unexpected activity.
• Make the world react consistently.
• Iterate on the whole experience, not isolated features.
• Ensure visual and behavioural quality is consistent enough that the world does not feel like disconnected demonstrations.

Unreal Engine and large-world tooling

• Unreal Engine 5 overview: https://www.unrealengine.com/unreal-engine-5
• World Partition documentation: https://dev.epicgames.com/documentation/en-us/unreal-engine/world-partition-in-unreal-engine
• City Sample overview: https://dev.epicgames.com/documentation/unreal-engine/city-sample-project-unreal-engine-demonstration

Extract principles:

• Stream world cells rather than loading the entire world.
• Separate world authoring from runtime loading.
• Use high-fidelity geometry selectively and efficiently.
• Use procedural tools as part of a controlled content pipeline.
• Measure actual performance on target hardware.

────────

29. Your first response

After reading this document and inspecting the repository, do not immediately write a large amount of game code.

Your first response must contain:

1. Your understanding of the PROJECT KEPLER vision in your own words.
2. The most important technical risks.
3. A realistic assessment of the planetary-scale ambition.
4. The recommended engine and architecture candidates, with trade-offs.
5. The proposed first vertical slice.
6. The first files and reports you will create.
7. The questions that genuinely block progress.

Then begin Phase 0.

Be ambitious in vision, conservative in unsupported claims, rigorous in engineering and relentless about building something the player can actually experience.