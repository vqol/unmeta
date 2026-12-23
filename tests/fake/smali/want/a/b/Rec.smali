.class final La/b/Rec;
.super Ljava/lang/Record;
.source "All.java"


# instance fields
.field private final a:I

.field private final b:Ljava/lang/String;


# direct methods
.method constructor <init>(ILjava/lang/String;)V
    .locals 0
    .param p1, "a"    # I
    .param p2, "b"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 36
    invoke-direct {p0}, Ljava/lang/Record;-><init>()V

    iput p1, p0, La/b/Rec;->a:I

    iput-object p2, p0, La/b/Rec;->b:Ljava/lang/String;

    return-void
.end method


# virtual methods
.method public a()I
    .locals 1

    .line 36
    iget v0, p0, La/b/Rec;->a:I

    return v0
.end method

.method public b()Ljava/lang/String;
    .locals 1

    .line 36
    iget-object v0, p0, La/b/Rec;->b:Ljava/lang/String;

    return-object v0
.end method

.method public final equals(Ljava/lang/Object;)Z
    .locals 1
    .param p1, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 36
    invoke-custom {p0, p1}, call_site_5("equals", (La/b/Rec;Ljava/lang/Object;)Z, La/b/Rec;, "a;b", instance-get@La/b/Rec;->a:I, instance-get@La/b/Rec;->b:Ljava/lang/String;)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .locals 1

    .line 36
    invoke-custom {p0}, call_site_6("hashCode", (La/b/Rec;)I, La/b/Rec;, "a;b", instance-get@La/b/Rec;->a:I, instance-get@La/b/Rec;->b:Ljava/lang/String;)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result v0

    return v0
.end method

.method public final toString()Ljava/lang/String;
    .locals 1

    .line 36
    invoke-custom {p0}, call_site_7("toString", (La/b/Rec;)Ljava/lang/String;, La/b/Rec;, "a;b", instance-get@La/b/Rec;->a:I, instance-get@La/b/Rec;->b:Ljava/lang/String;)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method
