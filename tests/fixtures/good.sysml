library package Vehicle {
    doc /* A library of vehicle kinds. */
    private import ScalarValues::*;
    private import Governance::Decision;
    private import ISQ::**;

    enum def Fuel { diesel; electric; hybrid = 2; }

    abstract part def Component {
        attribute mass : Real;
        attribute <n> 'display name' : String[0..1] default "";
    }

    part def Engine :> Component {
        attribute power : Real = 100.0;
        port fuelIn : FuelPort;
    }

    port def FuelPort { in item fuel : Fuel; }

    part def Truck specializes Component {
        part engine : Engine[1];
        part wheels : Component[4..6] ordered;
        ref part sibling : Truck[0..*];
        connect engine.fuelIn to tank.fuelOut;
        connection c : Link connect engine to wheels;
        bind engine.power = power;
        attribute power :> engine::power;
        attribute :>> mass = 1000;
        perform action drive : Drive;
        exhibit state s : Running;
        satisfy requirement r : Fast by engine;
        satisfy Fast by engine;
        allocate drive to engine;
        @Approved;
        #Tag part tagged : Engine;
    }

    connection def Link { end a : Component; end b : Component; }
    action def Drive { in speed : Real; }
    state def Running { entry; then idle; state idle; }

    requirement def Fast {
        subject truck : Truck;
        attribute limit : Real;
        require constraint { truck.engine.power > limit }
        assume constraint { limit > 0 }
        doc /* Goes fast. */
    }

    use case def Deliver { subject truck : Truck; actor driver; objective { doc /* arrive */ } }
    constraint def Bounded { in x : Real; x > 0 and x < 10 }
    calc def Sum { in a : Real; in b : Real; return : Real = a + b; }
    alias Motor for Engine;
    comment about Engine /* the engine */
    /* a bare comment */
    part def Tank { port fuelOut : ~FuelPort; }
}
